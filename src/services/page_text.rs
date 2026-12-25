use std::time::Instant;

use html5gum::{DefaultEmitter, Emitter, Error, ForwardingEmitter, StartTag, Token, Tokenizer};
use laravel::http::client::reqwest::Url;

/// How deep a page may be nested. What's deeper counts as part of the last one, as in browsers.
const MAX_DEPTH: usize = 256;

/// With less than this in its main part, a page probably marks something else that way.
const MIN_CHARS: usize = 200;

/// The most text that's kept of a page, in bytes. It counts while the text is written, because a page
/// can say in a few letters what takes thousands here.
const MAX_TEXT: usize = 1_600_000;

/// An address longer than this is of no use to anyone.
const MAX_ADDRESS: usize = 2_000;

/// How many links say where they lead. Working that out is what takes longest.
const MAX_LINKS: usize = 20_000;

/// The address of what has none.
const NOWHERE: &str = "about:blank";

/// What sites call the parts that aren't the page itself, such as MediaWiki's list of other languages.
const AROUND: [&str; 14] = [
    "breadcrumb",
    "breadcrumbs",
    "catlinks",
    "d-print-none",
    "mw-editsection",
    "mw-jump-link",
    "mw-portlet",
    "navbox",
    "no-print",
    "noprint",
    "print:hidden",
    "printfooter",
    "skip-link",
    "vector-dropdown",
];

/// A web page as someone would read it: no menus, scripts or anything that's hidden.
#[derive(Debug, Default, PartialEq, Eq)]
pub struct PageText {
    pub title: String,
    pub text: String,
    /// What it says about itself, for search engines and previews.
    pub summary: String,
    /// Where its site has the same page in Markdown.
    pub markdown: Option<String>,
}

/// Read a page's HTML. It goes through the page once and never builds a tree of it, so a hostile page
/// can't make this slow or run out of stack. None if it isn't done by then.
pub fn read(html: &str, address: &Url, until: Instant) -> Option<PageText> {
    let Reader {
        title,
        summary,
        markdown,
        main,
        body,
        all,
        ..
    } = go_through(html, Some(address), MAX_LINKS, until)?;
    let enough = |text: &Text| text.out.len() >= MIN_CHARS;
    let text = if enough(&main) && main.out.len() >= body.out.len() / 4 {
        main
    } else if enough(&body) {
        body
    } else {
        all
    };

    Some(PageText {
        title: title.out,
        text: text.out,
        summary: summary.out,
        markdown,
    })
}

/// Read HTML that isn't a page, such as a mail's, where every part someone would see counts. It has
/// no address of its own, so only links with a whole one say where they lead.
pub fn read_all(html: &str, until: Instant) -> Option<String> {
    let nowhere = Url::parse(NOWHERE).ok()?;

    go_through(html, Some(&nowhere), MAX_LINKS, until).map(|reader| reader.all.out)
}

/// The same as mail programs write it when they send HTML as plain text too, to compare the two:
/// nothing marks a heading, list or table, every link that doesn't lead where its words say has its
/// target after them, and a picture is there with what it says about itself. None if it's too much.
pub fn read_plainly(html: &str, until: Instant) -> Option<String> {
    let reader = go_through(html, None, usize::MAX, until)?;

    (!reader.is_too_deep && !reader.all.is_full()).then_some(reader.all.out)
}

/// Without an address it's read plainly.
fn go_through(html: &str, address: Option<&Url>, max_links: usize, until: Instant) -> Option<Reader> {
    let base = match address {
        Some(address) => address.clone(),
        None => Url::parse(NOWHERE).ok()?,
    };
    let mut reader = Reader {
        base,
        is_plain: address.is_none(),
        open: Vec::new(),
        too_deep: 0,
        is_too_deep: false,
        links_left: max_links,
        title: Text::default(),
        summary: Text::default(),
        markdown: None,
        main: Text::default(),
        body: Text::default(),
        all: Text::default(),
    };

    for (count, token) in tokens(html).enumerate() {
        if count % 256 == 0 && Instant::now() > until {
            return None;
        }

        match token {
            Token::StartTag(tag) => reader.start(&tag),
            Token::EndTag(tag) => reader.end(&tag.name),
            Token::String(text) => reader.text(&String::from_utf8_lossy(&text)),
            _ => {}
        }
    }

    // Browsers close what's still open...
    if reader.is_plain {
        reader.close(0);
    }

    Some(reader)
}

fn tokens(html: &str) -> impl Iterator<Item = Token> {
    let mut emitter = DefaultEmitter::default();
    // Without this, a script would be read as part of the page...
    emitter.naively_switch_states(true);

    Tokenizer::new_with_emitter(html, WithoutErrors(emitter)).map(|Ok(token)| token)
}

/// Leaves out what's wrong with a page. Those would wait in memory until the tag or text they're in ends,
/// and a hostile page has one for every letter.
struct WithoutErrors(DefaultEmitter);

impl ForwardingEmitter for WithoutErrors {
    type Token = Token;

    fn inner(&mut self) -> &mut impl Emitter<Token = Token> {
        &mut self.0
    }

    fn emit_error(&mut self, _: Error) {}

    fn should_emit_errors(&mut self) -> bool {
        false
    }
}

struct Reader {
    base: Url,
    is_plain: bool,
    open: Vec<Open>,
    /// How many are open beyond `MAX_DEPTH`.
    too_deep: usize,
    is_too_deep: bool,
    links_left: usize,
    title: Text,
    summary: Text,
    markdown: Option<String>,
    /// What the page itself calls its main part.
    main: Text,
    /// Everything but menus and the like.
    body: Text,
    all: Text,
}

struct Open {
    name: Vec<u8>,
    link: Option<String>,
    place: Place,
}

/// What something on a page belongs to, along with everything in it.
#[derive(Clone, Copy, Default)]
struct Place {
    hidden: bool,
    title: bool,
    main: bool,
    /// Menus, and what's around the content.
    around: bool,
    /// Where spaces and line breaks count.
    exact: bool,
}

impl Reader {
    fn place(&self) -> Place {
        self.open.last().map(|open| open.place).unwrap_or_default()
    }

    /// Where an address on the page leads, unless it's too long to be any use.
    fn resolve(&self, to: &str) -> Option<Url> {
        let to = (to.len() <= MAX_ADDRESS).then(|| self.base.join(to).ok()).flatten()?;

        (to.as_str().len() <= MAX_ADDRESS).then_some(to)
    }

    fn start(&mut self, tag: &StartTag<()>) {
        let name: &[u8] = &tag.name;
        let attribute = |name: &[u8]| {
            let value = tag.attributes.get(name)?;

            Some(String::from_utf8_lossy(value).trim().to_owned())
        };
        let before = self.place();
        let role = attribute(b"role").unwrap_or_default();
        let is_hidden = is_never_shown(name) || is_hidden(&attribute);

        if name == b"base"
            && let Some(base) = attribute(b"href").and_then(|to| self.resolve(&to))
        {
            self.base = base;
        }

        if name == b"link"
            && self.markdown.is_none()
            && attribute(b"rel").is_some_and(|rel| rel.eq_ignore_ascii_case("alternate"))
            && attribute(b"type").is_some_and(|kind| kind.eq_ignore_ascii_case("text/markdown"))
        {
            self.markdown = attribute(b"href").and_then(|to| self.resolve(&to)).map(String::from);
        }

        if name == b"meta"
            && self.summary.out.is_empty()
            && [b"name".as_slice(), b"property"]
                .into_iter()
                .filter_map(attribute)
                .any(|name| ["description", "og:description"].contains(&name.to_ascii_lowercase().as_str()))
            && let Some(says) = attribute(b"content")
        {
            self.summary.push(&says, false);
        }

        if !before.hidden && !is_hidden && !self.is_plain {
            self.each(|text| text.start(name));
        }

        if self.is_plain && !before.hidden && !is_hidden {
            self.all.leave(match name {
                b"td" | b"th" => Gap::Space,
                _ => gap_around(name),
            });

            if let Some(says) = attribute(b"alt").filter(|says| name == b"img" && !says.is_empty()) {
                // One without words is an emoji, and goes as it is...
                let says = if says.contains(char::is_alphanumeric) {
                    format!("[image: {says}]")
                } else {
                    says
                };
                self.all.push(&says, false);
            }
        }

        // The ones that need no end tag would stay open...
        if is_void(name)
            || (tag.self_closing && before.hidden)
            || (has_optional_end(name) && !is_hidden && role.is_empty())
        {
            return;
        }

        if self.open.len() == MAX_DEPTH {
            self.too_deep += 1;
            self.is_too_deep = true;
            return;
        }

        let link = attribute(b"href")
            // One on the same page leads nowhere new...
            .filter(|to| name == b"a" && !before.hidden && !is_hidden && !to.starts_with('#'))
            .filter(|_| self.links_left > 0)
            .and_then(|to| {
                let known = self.resolve(&to);

                if self.is_plain {
                    return Some(known.map_or(to, String::from));
                }

                known
                    .filter(|to| ["http", "https"].contains(&to.scheme()))
                    .map(String::from)
            });

        if link.is_some() {
            self.links_left -= 1;
            self.each(Text::start_link);
        }

        let is_around = attribute(b"class").is_some_and(|class| {
            class
                .split_ascii_whitespace()
                .any(|name| AROUND.contains(&name.to_ascii_lowercase().as_str()))
        });
        let is_main = before.main || matches!(name, b"main" | b"article") || role == "main";

        self.open.push(Open {
            name: name.to_vec(),
            link,
            place: Place {
                hidden: before.hidden || is_hidden,
                title: before.title || name == b"title",
                main: is_main,
                around: before.around
                    || is_around
                    || matches!(name, b"nav" | b"footer" | b"aside")
                    || (name == b"header" && !is_main)
                    || matches!(
                        role.as_str(),
                        "navigation" | "banner" | "contentinfo" | "complementary" | "search"
                    ),
                exact: before.exact || name == b"pre",
            },
        });
    }

    fn end(&mut self, name: &[u8]) {
        if self.too_deep > 0 && !has_optional_end(name) {
            self.too_deep -= 1;
            return;
        }

        if !self.place().hidden {
            self.each(|text| text.end(name));
        }

        let Some(at) = self.open.iter().rposition(|open| open.name == name) else {
            return;
        };

        self.close(at);
    }

    fn close(&mut self, at: usize) {
        while self.open.len() > at {
            if let Some(link) = self.open.last().and_then(|open| open.link.clone()) {
                if self.is_plain {
                    self.all.end_plain_link(&link);
                } else {
                    self.each(|text| text.end_link(&link));
                }
            }

            self.open.pop();
        }
    }

    fn text(&mut self, text: &str) {
        let place = self.place();

        if place.title {
            // Later ones are in pictures...
            if !place.hidden && self.title.out.is_empty() {
                self.title.push(text, false);
            }
        } else if !place.hidden {
            self.each(|kept| kept.push(text, place.exact));
        }
    }

    /// Do something to every text that what comes now belongs to.
    fn each(&mut self, change: impl Fn(&mut Text)) {
        let place = self.place();

        change(&mut self.all);

        if !place.around {
            change(&mut self.body);

            if place.main {
                change(&mut self.main);
            }
        }
    }
}

/// Text with as few spaces and line breaks as it can do with.
#[derive(Default)]
struct Text {
    out: String,
    gap: Gap,
    /// What goes before the next word, such as the dash of a list.
    mark: &'static str,
    link: Option<usize>,
}

#[derive(Clone, Copy, Default, PartialEq, Eq, PartialOrd, Ord)]
enum Gap {
    #[default]
    None,
    Space,
    Line,
    Paragraph,
}

impl Text {
    /// Add this, or as much of it as there's room for.
    fn write(&mut self, text: &str) {
        let room = MAX_TEXT.saturating_sub(self.out.len());

        self.out.push_str(&text[..text.floor_char_boundary(room)]);
    }

    fn is_full(&self) -> bool {
        self.out.len() >= MAX_TEXT
    }

    fn push(&mut self, text: &str, exact: bool) {
        if self.is_full() {
            return;
        }

        if exact {
            if !text.trim().is_empty() || !self.out.is_empty() {
                self.fill_gap();
                self.write(text);
            }

            return;
        }

        for word in text.split_inclusive(char::is_whitespace) {
            let trimmed = word.trim_end();

            if !trimmed.is_empty() {
                self.fill_gap();
                self.write(trimmed);
            }

            if trimmed.len() < word.len() {
                self.leave(Gap::Space);
            }
        }
    }

    fn fill_gap(&mut self) {
        let starts_link = self.link == Some(self.out.len());

        if !self.out.is_empty() {
            self.write(match self.gap {
                Gap::None => "",
                Gap::Space => " ",
                Gap::Line => "\n",
                Gap::Paragraph => "\n\n",
            });
        }

        self.write(self.mark);
        self.gap = Gap::None;
        self.mark = "";

        // A link around a heading or a whole item is only the words in it...
        if starts_link {
            self.link = Some(self.out.len());
        }
    }

    fn leave(&mut self, gap: Gap) {
        self.gap = self.gap.max(gap);
    }

    fn start(&mut self, name: &[u8]) {
        self.leave(gap_around(name));

        match name {
            b"h1" => self.mark = "# ",
            b"h2" => self.mark = "## ",
            b"h3" => self.mark = "### ",
            b"h4" | b"h5" | b"h6" => self.mark = "#### ",
            b"li" => self.mark = "- ",
            b"td" | b"th" => {
                self.leave(Gap::Space);
                self.mark = "| ";
            }
            _ => {}
        }
    }

    fn end(&mut self, name: &[u8]) {
        let gap = gap_around(name);

        if gap >= Gap::Line {
            // One that had no words in it...
            self.mark = "";
        }

        self.leave(gap);
    }

    fn start_link(&mut self) {
        self.link = Some(self.out.len());
    }

    /// Say where a link leads, unless its words do.
    fn end_plain_link(&mut self, to: &str) {
        let bare = |text: &str| {
            let text = text.trim().to_ascii_lowercase();
            let bare = ["https://", "http://", "mailto:", "tel:"]
                .iter()
                .find_map(|scheme| text.strip_prefix(scheme))
                .unwrap_or(&text);

            bare.trim_end_matches('/').to_owned()
        };
        let words = self
            .link
            .take()
            .and_then(|from| self.out.get(from..))
            .unwrap_or_default();

        if bare(words) != bare(to) {
            self.leave(Gap::Space);
            self.push(&format!("<{to}>"), false);
        }
    }

    /// Say where a link leads, if it has any words.
    fn end_link(&mut self, to: &str) {
        let Some(from) = self.link.take() else {
            return;
        };
        // Half an address leads somewhere else...
        if self.out.len() + to.len() + 4 > MAX_TEXT {
            return;
        }

        let words = &self.out[from..];
        let Some(first) = words.find(|c: char| !c.is_whitespace()) else {
            return;
        };

        self.out.insert(from + first, '[');
        self.out.push_str("](");
        self.out.push_str(to);
        self.out.push(')');
    }
}

fn gap_around(name: &[u8]) -> Gap {
    match name {
        b"p" | b"h1" | b"h2" | b"h3" | b"h4" | b"h5" | b"h6" | b"blockquote" | b"pre" | b"table" | b"ul" | b"ol"
        | b"dl" | b"hr" | b"article" | b"section" | b"figure" => Gap::Paragraph,
        b"br" | b"div" | b"li" | b"tr" | b"dt" | b"dd" | b"main" | b"header" | b"footer" | b"nav" | b"aside"
        | b"address" | b"details" | b"summary" | b"figcaption" | b"form" | b"fieldset" | b"caption" | b"body" => {
            Gap::Line
        }
        _ => Gap::None,
    }
}

fn is_void(name: &[u8]) -> bool {
    matches!(
        name,
        b"area"
            | b"base"
            | b"br"
            | b"col"
            | b"embed"
            | b"hr"
            | b"img"
            | b"input"
            | b"link"
            | b"meta"
            | b"param"
            | b"source"
            | b"track"
            | b"wbr"
    )
}

fn has_optional_end(name: &[u8]) -> bool {
    matches!(
        name,
        b"html"
            | b"head"
            | b"body"
            | b"p"
            | b"li"
            | b"dt"
            | b"dd"
            | b"tr"
            | b"td"
            | b"th"
            | b"tbody"
            | b"thead"
            | b"tfoot"
            | b"colgroup"
            | b"option"
            | b"optgroup"
            | b"rp"
            | b"rt"
    )
}

fn is_never_shown(name: &[u8]) -> bool {
    matches!(
        name,
        b"script"
            | b"style"
            | b"noscript"
            | b"template"
            | b"svg"
            | b"iframe"
            | b"object"
            | b"canvas"
            | b"audio"
            | b"video"
            | b"select"
            | b"button"
            | b"textarea"
            | b"dialog"
    )
}

/// Someone looking at the page wouldn't see it either.
fn is_hidden(attribute: &impl Fn(&[u8]) -> Option<String>) -> bool {
    let style: String = attribute(b"style")
        .unwrap_or_default()
        .to_ascii_lowercase()
        .split_whitespace()
        .collect();

    attribute(b"hidden").is_some()
        || attribute(b"aria-hidden").is_some_and(|value| value == "true")
        || style.contains("display:none")
        || style.contains("visibility:hidden")
}

#[cfg(test)]
mod tests {
    use std::time::Duration;

    use super::*;

    fn text(html: &str) -> PageText {
        let address = Url::parse("https://example.com/blog/post").expect("an address");

        // Slow is for whoever watches the tests to see. A busy machine isn't a mistake...
        read(html, &address, Instant::now() + Duration::from_secs(3600)).expect("in time")
    }

    #[test]
    fn a_page_reads_like_a_page() {
        let filler = "Oats keep for a year. ".repeat(12);
        let page = text(&format!(
            "<!doctype html><html><head><title>All about\n oats &amp; more</title><style>p {{}}</style></head>\
             <body><header>Shop</header><nav><a href=/>Home</a></nav><main><header><h1>Oats</h1></header>\
             <p>They are <b>good</b>,\n  says <a href='../who'>Ada</a>.<p>{filler}\
             <ul><li>Rolled<li>Steel <em>cut</em></ul><table><tr><th>Kind<th>Price<tr><td>Rolled<td>2</table>\
             <pre>let a = 1;\n  b</pre><a href='#top'>Up</a><a href=/x><svg><title>Icon</title></svg></a>\
             <button>Share</button><script>if (a < b) {{ '<p>no</p>' }}</script></main><footer>Imprint</footer>"
        ));

        assert_eq!(page.title, "All about oats & more");
        assert_eq!(
            page.text,
            format!(
                "# Oats\n\nThey are good, says [Ada](https://example.com/who).\n\n{}\n\n- Rolled\n- Steel cut\n\n\
                 | Kind | Price\n| Rolled | 2\n\nlet a = 1;\n  b\n\nUp",
                filler.trim()
            )
        );
    }

    #[test]
    fn a_page_without_a_main_part_leaves_out_its_menus() {
        let long = "Words and more words. ".repeat(20);
        let page = text(&format!("<nav>Menu</nav><div>{long}</div><footer>Imprint</footer>"));
        assert_eq!(page.text, long.trim());

        // With nothing else on it, they're better than nothing...
        assert_eq!(text("<nav>Menu</nav><p>Hi").text, "Menu\n\nHi");

        // One small part that says it's the main one isn't all there is...
        let page = text(&format!("<article>Ad</article><div>{long}</div>"));
        assert!(page.text.contains("Words"));
    }

    #[test]
    fn what_only_leads_elsewhere_is_left_out() {
        let long = "Words and more words. ".repeat(20);
        let page = text(&format!(
            "<main><h1>Oat</h1><div class='vector-dropdown x'><ul><li><a href=/fi>Suomi</a></ul></div>{long}\
             <h2>Uses<span class=mw-editsection>[edit]</span></h2><p>Porridge<div class=noprint>Share</div></main>"
        ));

        assert_eq!(page.text, format!("# Oat\n\n{}\n\n## Uses\n\nPorridge", long.trim()));
    }

    #[test]
    fn a_link_holds_only_its_words() {
        assert_eq!(
            text("<a href=/a><h2>Oats</h2></a><ul><li><a href=/b>Tea</a></ul>").text,
            "## [Oats](https://example.com/a)\n\n- [Tea](https://example.com/b)"
        );
    }

    #[test]
    fn a_page_says_what_else_there_is_of_it() {
        let page = text(
            "<head><link rel=alternate type=application/rss+xml href=/feed><link rel=alternate type=text/markdown \
             href=post.md><meta property=og:description content='All about oats'><meta name=description content=No>\
             </head><body><div id=app></div>",
        );

        assert_eq!(page.markdown.as_deref(), Some("https://example.com/blog/post.md"));
        assert_eq!((page.summary.as_str(), page.text.as_str()), ("All about oats", ""));
    }

    #[test]
    fn what_nobody_would_see_is_left_out() {
        for hidden in [
            "<div hidden>secret<div>secret</div>secret</div>",
            "<p style='color: red; Display : none'>secret</p>",
            "<span aria-hidden=true>secret</span>",
            "<!-- secret -->",
            "<template><p>secret</template>",
            "<noscript>secret</noscript>",
            "<textarea>secret</textarea>",
        ] {
            assert_eq!(text(&format!("{hidden}<p>Seen</p>")).text, "Seen", "{hidden}");
        }
    }

    #[test]
    fn a_mail_keeps_all_that_can_be_seen() {
        let long = "Words and more words. ".repeat(20);
        let html = format!(
            "<header>Hi</header><main>{long}</main><p hidden>secret</p><footer>Bye <a href=/x>here</a> \
             <a href=https://example.com/y>there</a></footer>"
        );
        let text = read_all(&html, Instant::now() + Duration::from_secs(3600)).expect("in time");

        assert_eq!(
            text,
            format!("Hi\n{}\nBye here [there](https://example.com/y)", long.trim())
        );
    }

    #[test]
    fn a_small_page_never_becomes_a_large_one() {
        let long = format!("https://example.com/{}", "b".repeat(1_900));

        for html in [
            // Every link says where it leads, and a few letters in it can stand for thousands...
            format!("<base href='{long}/'>{}", "<a href=x>y</a>".repeat(100_000)),
            format!("<base href='{long}{long}/'>{}", "<a href=x>y</a>".repeat(100_000)),
            format!("<main><base href='{long}/'>{}", "<li><a href=x>y</a>".repeat(100_000)),
            format!("<pre>{}</pre>", "word ".repeat(1_000_000)),
            "<td>a".repeat(800_000),
        ] {
            let page = text(&html);
            assert!(page.text.len() <= 1_700_000, "{}", page.text.len());
        }

        // An address nobody can read is left out, and its words aren't...
        let page = text(&format!(
            "<p><a href='/{}'>Oats</a> <a href=/b>Tea</a>",
            "a".repeat(2_000)
        ));
        assert_eq!(page.text, "Oats [Tea](https://example.com/b)");
        let page = text(&format!("<base href='{long}{long}/'><a href=b>Tea</a>"));
        assert_eq!(page.text, "[Tea](https://example.com/blog/b)");
    }

    #[test]
    fn a_broken_page_leaves_nothing_piling_up() {
        // Everything found in one tag or text waits in memory until that ends...
        for piece in ["\"", "=", "\u{1}", "\0", "&#1;"] {
            let many = piece.repeat(500_000);

            for html in [many.clone(), format!("<p {many}>"), format!("<title>{many}</title>")] {
                let count = tokens(&html).count();
                assert!(count <= 3, "{count} for {piece:?}");
            }
        }
    }

    #[test]
    fn a_hostile_page_is_read_to_its_end() {
        for html in [
            "<div>".repeat(400_000),
            "<a href=/x>a".repeat(200_000),
            format!("{}{}", "<b>".repeat(300), "</i>".repeat(400_000)),
            "<ul><li>".repeat(300_000),
            "<".repeat(2_000_000),
            format!("<p {}>", "a ".repeat(500_000)),
            "<!--".repeat(500_000),
        ] {
            text(&html);
        }

        // Whoever waits for it gives up, and so does this...
        let address = Url::parse("https://example.com").expect("an address");
        assert_eq!(read(&"<p>a".repeat(1_000_000), &address, Instant::now()), None);

        // What comes after it still counts...
        let deep = format!("{}deep{}<p>After", "<div>".repeat(1000), "</div>".repeat(1000));
        assert_eq!(text(&deep).text, "deep\n\nAfter");
    }
}
