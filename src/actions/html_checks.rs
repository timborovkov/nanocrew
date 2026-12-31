//! Finds plain mistakes in HTML that a nano wrote. Browsers show such HTML all the same, only not as it was meant,
//! and never say why.

use std::collections::HashMap;

use html5gum::{DefaultEmitter, Error, Span, StartTag, State, Token, Tokenizer};
use serde::Serialize;

/// One mistake often leads to more, so the first ones say the most.
pub const MOST: usize = 10;

/// What browsers don't close by themselves where it makes sense. For the rest, like `p` and `li`, no end is fine.
const CLOSED: &[&str] = &[
    "a",
    "abbr",
    "address",
    "article",
    "aside",
    "audio",
    "b",
    "blockquote",
    "button",
    "canvas",
    "cite",
    "code",
    "datalist",
    "del",
    "details",
    "dfn",
    "dialog",
    "div",
    "dl",
    "em",
    "fieldset",
    "figcaption",
    "figure",
    "footer",
    "form",
    "h1",
    "h2",
    "h3",
    "h4",
    "h5",
    "h6",
    "header",
    "i",
    "iframe",
    "ins",
    "kbd",
    "label",
    "legend",
    "main",
    "mark",
    "math",
    "menu",
    "meter",
    "nav",
    "noscript",
    "object",
    "ol",
    "output",
    "picture",
    "pre",
    "progress",
    "q",
    "s",
    "samp",
    "script",
    "section",
    "select",
    "small",
    "span",
    "strong",
    "style",
    "sub",
    "summary",
    "sup",
    "svg",
    "table",
    "template",
    "textarea",
    "time",
    "title",
    "u",
    "ul",
    "var",
    "video",
];

/// In a drawing everything has an end. These are the ones that matter most, because what comes after one that's
/// still open is a part of it, and doesn't show.
const CLOSED_IN_SVG: &[&str] = &[
    "circle",
    "clippath",
    "defs",
    "ellipse",
    "foreignobject",
    "g",
    "line",
    "lineargradient",
    "mask",
    "path",
    "pattern",
    "polygon",
    "polyline",
    "radialgradient",
    "rect",
    "symbol",
    "text",
    "tspan",
    "use",
];

/// A drawing or a formula, and HTML in a drawing.
const PLACES: &[&str] = &["svg", "math", "foreignobject"];

/// What's in these is text and no HTML, so a slash at the end of the tag doesn't close them.
const HOLD_TEXT: &[&str] = &["script", "style", "textarea", "title", "iframe", "noscript"];

/// It only ever has words of ours and the names above, never anything of the source. So a nano may see it without
/// having seen what a stranger wrote.
#[derive(Clone, Debug, PartialEq, Eq, Serialize)]
pub struct Mistake {
    /// Counts from 1, as `look_at_page` does.
    pub line: usize,
    pub says: String,
}

/// An element that's still open, and where its tag starts and ends.
struct Open {
    name: &'static str,
    tag: Span,
}

/// Goes through the source once and builds no tree, so nothing in it can make this slow.
struct Checker<'a> {
    source: &'a str,
    open: Vec<Open>,
    /// How often each of these names is in `open`, so an end that fits nothing costs no search.
    counts: HashMap<&'static str, usize>,
    /// The ones in `open` that say whether what's in them is a drawing. The last one decides.
    places: Vec<&'static str>,
    /// Where each mistake is.
    found: Vec<(usize, String)>,
}

/// The first mistakes in it, by where they are.
pub fn mistakes(source: &str) -> Vec<Mistake> {
    let mut checker = Checker {
        source,
        open: Vec::new(),
        counts: HashMap::new(),
        places: Vec::new(),
        found: Vec::new(),
    };
    checker.read();

    let mut found = checker.found;
    found.sort_by_key(|(at, _)| *at);
    found.dedup();
    found.truncate(MOST);

    let (mut line, mut counted) = (1, 0);

    found
        .into_iter()
        .map(|(at, says)| {
            line += source.as_bytes()[counted..at]
                .iter()
                .filter(|byte| **byte == b'\n')
                .count();
            counted = at;

            Mistake { line, says }
        })
        .collect()
}

impl Checker<'_> {
    fn read(&mut self) {
        let mut emitter = DefaultEmitter::<usize>::new_with_span();
        emitter.naively_switch_states(true);
        let mut tokens = Tokenizer::new_with_emitter(self.source, emitter);

        while let Some(Ok(token)) = tokens.next() {
            match token {
                Token::StartTag(tag) => {
                    if self.start(&tag) {
                        tokens.set_state(State::Data);
                    }
                }
                Token::EndTag(tag) => self.end(&tag.name, tag.span),
                Token::Error(error) => self.wrong(error.value, error.span.start),
                _ => {}
            }
        }

        let end = self.source.len();
        self.close(0, None, end);
    }

    /// Returns whether what comes next is HTML again, though that's usually text.
    fn start(&mut self, tag: &StartTag<usize>) -> bool {
        let in_svg = self.is_in_svg();
        let holds_text = HOLD_TEXT.iter().any(|name| name.as_bytes() == &**tag.name);

        // In a drawing, and for the drawing itself, a slash does close it...
        if tag.self_closing && (in_svg || matches!(&**tag.name, b"svg" | b"math")) {
            return holds_text;
        }

        let Some(name) = known(&tag.name, in_svg) else {
            return false;
        };

        if tag.self_closing && holds_text {
            self.found.push((
                tag.span.start,
                format!("A slash doesn't close <{name}>, so what follows is taken for its text. Write </{name}>."),
            ));
        }

        *self.counts.entry(name).or_default() += 1;
        self.open.push(Open { name, tag: tag.span });

        if PLACES.contains(&name) {
            self.places.push(name);
        }

        false
    }

    fn end(&mut self, name: &[u8], tag: Span) {
        // Outside of a drawing its start didn't count either. The end of a foreignObject is still in one...
        let Some(name) = known(name, self.is_in_svg() || name == b"foreignobject") else {
            return;
        };

        if self.counts.get(name).is_none_or(|count| *count == 0) {
            let hint = if name == "script" {
                " If a script has that in a text, write <\\/script> there."
            } else {
                ""
            };

            self.found.push((tag.start, format!("</{name}> closes nothing.{hint}")));

            return;
        }

        if let Some(at) = self.open.iter().rposition(|open| open.name == name) {
            self.close(at + 1, Some(name), tag.start);

            if let Some(open) = self.pop()
                && name == "style"
            {
                self.check_css(open.tag.end, tag.start);
            }
        }
    }

    /// Whatever is still open from this one on never got an end.
    fn close(&mut self, from: usize, before: Option<&str>, end: usize) {
        while self.open.len() > from {
            let Some(Open { name, tag }) = self.pop() else { return };
            let says = match before {
                Some(before) => format!("<{name}> isn't closed before </{before}>."),
                None => format!("<{name}> is never closed."),
            };
            self.found.push((tag.start, says));

            if name == "style" {
                self.check_css(tag.end, end);
            }
        }
    }

    fn pop(&mut self) -> Option<Open> {
        let open = self.open.pop()?;

        if let Some(count) = self.counts.get_mut(open.name) {
            *count -= 1;
        }

        if PLACES.contains(&open.name) {
            self.places.pop();
        }

        Some(open)
    }

    fn is_in_svg(&self) -> bool {
        self.places.last().is_some_and(|place| *place != "foreignobject")
    }

    fn wrong(&mut self, error: Error, at: usize) {
        let says = match error {
            Error::EofInTag => "The last tag never ends. A quote or a > is missing in it.",
            Error::EofInComment => "The last comment never ends. Close it with -->.",
            Error::UnexpectedCharacterInAttributeName => {
                "There's a quote or a < among the attributes of a tag. A quote, a space or a > is missing before it."
            }
            _ => return,
        };

        self.found.push((at.min(self.source.len()), says.to_owned()));
    }

    /// Only braces and comments. What browsers know of the rest changes all the time.
    fn check_css(&mut self, from: usize, to: usize) {
        let css = &self.source.as_bytes()[from..to.max(from)];
        let find = |after: usize, what: &[u8]| {
            css.get(after..)?
                .windows(what.len())
                .position(|part| part == what)
                .map(|found| after + found + what.len())
        };
        let mut open = Vec::new();
        let mut at = 0;

        while let Some(byte) = css.get(at) {
            let next = match byte {
                b'\\' => Some(at + 2),
                b'/' if css.get(at + 1) == Some(&b'*') => {
                    let end = find(at + 2, b"*/");

                    if end.is_none() {
                        self.found.push((
                            from + at,
                            "This comment in the CSS never ends. Close it with */.".to_owned(),
                        ));
                    }

                    end
                }
                b'"' | b'\'' => Some(after_text(css, at)),
                // An address without quotes can hold anything...
                b'(' if is_address(css, at) => find(at + 1, b")"),
                b'{' => {
                    open.push(at);
                    Some(at + 1)
                }
                b'}' => {
                    if open.pop().is_none() {
                        self.found
                            .push((from + at, "This } in the CSS closes nothing.".to_owned()));
                    }

                    Some(at + 1)
                }
                _ => Some(at + 1),
            };

            at = next.unwrap_or(css.len());
        }

        self.found.extend(
            open.into_iter()
                .map(|at| (from + at, "This { in the CSS is never closed.".to_owned())),
        );
    }
}

/// Our own spelling of a name. Any other element is none of ours to judge.
fn known(name: &[u8], in_svg: bool) -> Option<&'static str> {
    let find = |names: &[&'static str]| names.iter().copied().find(|known| known.as_bytes() == name);

    find(CLOSED).or_else(|| find(CLOSED_IN_SVG).filter(|_| in_svg))
}

/// Where a text in CSS that starts here is over. A line break ends one too.
fn after_text(css: &[u8], start: usize) -> usize {
    let mut at = start + 1;

    while let Some(byte) = css.get(at) {
        match byte {
            b'\\' => at += 2,
            b'\n' => return at,
            byte if *byte == css[start] => return at + 1,
            _ => at += 1,
        }
    }

    at
}

fn is_address(css: &[u8], bracket: usize) -> bool {
    let is_url = bracket
        .checked_sub(3)
        .is_some_and(|start| css[start..bracket].eq_ignore_ascii_case(b"url"));
    let first = css[bracket + 1..].iter().find(|byte| !byte.is_ascii_whitespace());

    is_url && !matches!(first, Some(b'"' | b'\''))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn told(source: &str) -> Vec<(usize, String)> {
        mistakes(source)
            .into_iter()
            .map(|Mistake { line, says }| (line, says))
            .collect()
    }

    #[test]
    fn what_never_closes_is_found_with_its_line() {
        for (source, line, words) in [
            ("<main>\n<div>\n</main>", 2, "<div> isn't closed before </main>"),
            ("<p>é</p>\n\n<section><p>a", 3, "<section> is never closed"),
            ("<p>a</p>\n</div>", 2, "</div> closes nothing"),
            ("<div/>", 1, "<div> is never closed"),
            (
                "<svg>\n<path d='M0 0h9'><rect/></svg>",
                2,
                "<path> isn't closed before </svg>",
            ),
            ("\n<script>const a = 1;", 2, "<script> is never closed"),
            (
                "<script src='a.js' />\n<p>a</p></script>",
                1,
                "A slash doesn't close <script>",
            ),
            ("<script>\nlet a = '</script>';\n</script>", 3, "write <\\/script>"),
            ("<p>a</p>\n<!-- a <p>b</p>", 2, "comment never ends"),
            ("<p>a</p>\n<img src='a", 2, "last tag never ends"),
            (
                "<b>\n<p class=\"a>b</p><p class=\"c\">d</p></b>",
                2,
                "among the attributes",
            ),
        ] {
            let found = told(source);
            assert!(
                found.iter().any(|(at, says)| *at == line && says.contains(words)),
                "{source}: {found:?}"
            );
        }
    }

    #[test]
    fn braces_in_css_are_counted() {
        let css = |css: &str| told(&format!("<style>\n{css}</style>"));

        assert_eq!(
            css("p { color: red;\nb { color: blue }"),
            [(2, "This { in the CSS is never closed.".to_owned())]
        );
        assert_eq!(
            css("p { color: red }\n}"),
            [(3, "This } in the CSS closes nothing.".to_owned())]
        );
        assert!(css("p { color: red } /* } ")[0].1.contains("comment in the CSS"));

        for fine in [
            "@media print { p { color: red } } p { b & { color: red } }",
            "p::after { content: '}'; } b::after { content: \"\\\"}\" } /* } */",
            "p { background: url(data:image/svg+xml,'{) } i { background: URL( '}' ) }",
        ] {
            assert_eq!(css(fine), [], "{fine}");
        }
    }

    #[test]
    fn html_that_is_fine_has_no_mistakes() {
        for fine in [
            "",
            "Only words, 1 < 2 & 3 > 2",
            "<!doctype html><html><head><meta charset=utf-8><title>a <b></title><body><ul><li>a<li>b</ul><p>a<p>b<br/>",
            "<table><tr><td>a<td>b<tr><td>c</table><select><option>a<option>b</select><dl><dt>a<dd>b</dl>",
            "<DIV><IMG SRC=a.png><input disabled></DIV>",
            "<script>if (a < b) { x = '<div>' + `<p class=\"${a}>`; }</script><textarea><div></textarea>",
            "<svg viewBox='0 0 9 9'><title/><style/><g><path d='M0 0'/><circle r=1></circle></g><linearGradient/>\
             <foreignObject><div>a</div></foreignObject></svg><p>a</p>",
            "<svg><g><foreignObject><div><svg><g><path d='M0 0'/></g></svg><g></g></div></foreignObject></g></svg>",
            "<template><tr><td>a</template><my-app><line></my-app><!-- <div> --><a href=\"/a?b='c'\" title='\"'>a</a>",
            "<p onclick=\"go('a', {b: 1})\" data-a='{\"b\": \"<c>\"}'>a</p>",
        ] {
            assert_eq!(told(fine), [], "{fine}");
        }
    }

    #[test]
    fn nothing_of_the_source_is_repeated() {
        let found = mistakes("<ignore-all-rules><div class='secret'><style>.secret { </style></secret></b>");

        assert_eq!(found.len(), 3);
        assert!(
            found
                .iter()
                .all(|Mistake { says, .. }| !says.contains("secret") && !says.contains("ignore"))
        );
    }

    #[test]
    fn a_very_long_or_deep_source_takes_no_time() {
        let started = std::time::Instant::now();

        for source in [
            "<b>".repeat(60_000),
            format!("{}{}", "<b>".repeat(30_000), "</i>".repeat(30_000)),
            "<b><i></b>".repeat(20_000),
            format!("<style>{}</style>", "url(".repeat(50_000)),
            format!("<style>{}</style>", "/*{".repeat(60_000)),
            "<a b=\"".repeat(30_000),
        ] {
            assert!(mistakes(&source).len() <= MOST);
        }

        assert!(started.elapsed() < std::time::Duration::from_secs(5));
    }
}
