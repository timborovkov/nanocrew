//! Makes a PDF of a text on a nano's computer, so it needn't find out how each time.
//!
//! Whatever is in the file, the page that's printed runs no scripts and loads nothing, neither from the web nor
//! from the computer. Its pictures are put into it here, and only come from the nano's workspace.

use std::collections::HashMap;
use std::ops::Range;
use std::path::Path;

use base64::Engine;
use base64::prelude::BASE64_STANDARD;
use percent_encoding::percent_decode_str;
use pulldown_cmark::{CowStr, Event, Options, Parser, Tag, TagEnd, html};

use crate::actions::{pictures, sources};
use crate::models::Nano;
use crate::services::pdf;
use crate::services::sandbox::{MAX_WRITE_BYTES, Sandbox};

/// How long a text can be. Books are a tenth of that.
const MAX_TEXT_BYTES: usize = 5 * 1024 * 1024;
const MAX_PICTURES: usize = 100;

const WORKSPACE: &str = "/workspace/";

/// Comes before everything else, so nothing in the file can come first. Scripts would be stopped by it too.
const NOTHING_LOADS: &str = "<!doctype html><meta charset=\"utf-8\"><meta http-equiv=\"Content-Security-Policy\" \
    content=\"default-src 'none'; img-src data:; font-src data:; style-src 'unsafe-inline'\">";

const LOOK: &str = "<style>
    @page { size: A4; margin: 22mm 20mm; @bottom-center { content: counter(page); font: 9pt sans-serif; color: #666 } }
    body { font: 11pt/1.55 Inter, 'Noto Sans', sans-serif; color: #111; overflow-wrap: break-word }
    h1, h2, h3, h4, h5, h6 { line-height: 1.25; margin: 1.6em 0 .5em; break-after: avoid }
    h1 { font-size: 22pt } h2 { font-size: 16pt } h3 { font-size: 13pt } h4, h5, h6 { font-size: 11pt }
    body > :first-child { margin-top: 0 }
    p, li { orphans: 2; widows: 2 }
    a { color: #1a56b0 }
    img { max-width: 100%; max-height: 230mm }
    pre, code { font-family: 'DejaVu Sans Mono', monospace; font-size: 9pt }
    pre { white-space: pre-wrap; background: #f4f4f5; padding: 3mm; border-radius: 2mm }
    pre.plain { background: none; padding: 0; margin: 0 }
    blockquote { margin: 1em 0; padding-left: 4mm; border-left: 1mm solid #ddd; color: #444 }
    table { border-collapse: collapse; margin: 1em 0 } tr { break-inside: avoid }
    th, td { border: .3mm solid #ccc; padding: 1.5mm 2.5mm; text-align: left; vertical-align: top }
    hr { border: 0; border-top: .3mm solid #ccc; margin: 2em 0 }
</style>";

/// A file as a PDF. One that is a PDF already stays as it is.
pub async fn pdf_of(nano: &Nano, sandbox: &Sandbox, path: &str) -> laravel::Result<Vec<u8>> {
    let bytes = sandbox.copy_file(&nano.sandbox, path).await?;

    if pdf::is_one(&bytes) {
        return Ok(bytes);
    }

    let text = String::from_utf8(bytes)
        .ok()
        .filter(|text| !text.contains('\0'))
        .ok_or_else(|| {
            refused(format!(
                "{path} isn't Markdown, HTML or plain text, so make the PDF yourself. For office files, run `soffice \
                 --headless --convert-to pdf`. Then give the PDF."
            ))
        })?;

    if text.trim().is_empty() {
        return Err(refused(format!("{path} is empty.")));
    }

    if text.len() > MAX_TEXT_BYTES {
        return Err(refused(format!(
            "{path} is more than {} MB, which is too much for one PDF. Split it up.",
            MAX_TEXT_BYTES >> 20
        )));
    }

    let Sheet { html, pictures } = sheet(path, &text);
    let page = with_pictures(nano, sandbox, html, &pictures).await?;

    sandbox.print(&nano.sandbox, &page).await
}

/// What the PDF of a file is called.
pub fn named_after(path: &str) -> String {
    match path.rsplit_once('.') {
        Some((start, ending)) if !start.is_empty() && !start.ends_with('/') && !ending.contains('/') => {
            format!("{start}.pdf")
        }
        _ => format!("{path}.pdf"),
    }
}

/// A page, and the pictures that Markdown names in it.
struct Sheet {
    html: String,
    pictures: Vec<String>,
}

fn sheet(path: &str, text: &str) -> Sheet {
    let text = text.trim_start_matches('\u{feff}');
    let ending = Path::new(path).extension().and_then(|ending| ending.to_str());

    match ending.unwrap_or_default().to_ascii_lowercase().as_str() {
        "html" | "htm" => Sheet {
            html: format!("{NOTHING_LOADS}{}", staying_put(text)),
            pictures: Vec::new(),
        },
        "md" | "markdown" => markdown(path, text),
        _ => Sheet {
            html: format!("{}<pre class=\"plain\">{}</pre>", start(&name_of(path)), escaped(text)),
            pictures: Vec::new(),
        },
    }
}

fn markdown(path: &str, text: &str) -> Sheet {
    let options = Options::ENABLE_TABLES
        | Options::ENABLE_STRIKETHROUGH
        | Options::ENABLE_TASKLISTS
        | Options::ENABLE_FOOTNOTES
        | Options::ENABLE_YAML_STYLE_METADATA_BLOCKS;
    let mut pictures = Vec::new();
    let mut title = String::new();
    let mut in_title = false;

    let events: Vec<_> = Parser::new_ext(text, options)
        .map(|event| {
            match &event {
                Event::Start(Tag::Heading { .. }) if title.is_empty() => in_title = true,
                Event::End(TagEnd::Heading(_)) => in_title = false,
                Event::Text(words) | Event::Code(words) if in_title => title.push_str(words),
                _ => {}
            }

            match event {
                Event::Start(Tag::Image {
                    link_type,
                    dest_url,
                    title,
                    id,
                }) => Event::Start(Tag::Image {
                    link_type,
                    dest_url: match beside(path, &dest_url) {
                        Some(picture) => {
                            pictures.push(picture);
                            CowStr::from(place_of(pictures.len() - 1))
                        }
                        None => dest_url,
                    },
                    title,
                    id,
                }),
                event => event,
            }
        })
        .collect();
    let mut body = String::new();
    html::push_html(&mut body, events.into_iter());

    let title = if title.trim().is_empty() { name_of(path) } else { title };

    Sheet {
        html: format!("{}{}", start(&title), staying_put(&body)),
        pictures,
    }
}

/// Where a picture that Markdown names is in the workspace, unless it's from a site.
fn beside(path: &str, address: &str) -> Option<String> {
    let is_elsewhere = address.is_empty() || address.starts_with("//") || address.contains(':');

    if is_elsewhere {
        return None;
    }

    let address = address.split(['?', '#']).next().unwrap_or_default();
    let address = percent_decode_str(address).decode_utf8_lossy().into_owned();

    if address.starts_with('/') {
        return Some(address);
    }

    let folder = path.rsplit_once('/').map_or("", |(folder, _)| folder);
    let mut parts: Vec<&str> = folder.split('/').collect();

    for part in address.split('/') {
        match part {
            ".." => {
                parts.pop();
            }
            "." => {}
            part => parts.push(part),
        }
    }

    let parts: Vec<&str> = parts.into_iter().filter(|part| !part.is_empty()).collect();

    Some(parts.join("/"))
}

/// What stands for a picture until it's there.
fn place_of(number: usize) -> String {
    format!("nanocrew-picture:{number}")
}

/// Put the pictures of the workspace into the page.
async fn with_pictures(nano: &Nano, sandbox: &Sandbox, mut page: String, named: &[String]) -> laravel::Result<String> {
    let markup = markup(&page);
    let mut in_html = sources::workspace_pictures(&page);
    // Text can name one too, such as code that saves it, and that has to stay as it is...
    in_html.retain(|at| {
        let before = markup.partition_point(|range| range.start <= at.start);

        before > 0 && at.end <= markup[before - 1].end
    });

    if in_html.len() + named.len() > MAX_PICTURES {
        return Err(refused(format!("A PDF can have at most {MAX_PICTURES} pictures.")));
    }

    let mut drawn: HashMap<String, String> = HashMap::new();
    let mut bytes = page.len();
    let paths = in_html.iter().map(|at| page[at.clone()].to_owned());

    for path in paths.chain(named.iter().cloned()) {
        if !drawn.contains_key(&path) {
            let picture = draw(nano, sandbox, &path).await?;
            drawn.insert(path.clone(), picture);
        }

        bytes += drawn[&path].len();

        if bytes > MAX_WRITE_BYTES {
            return Err(refused(format!(
                "The pictures are more than {} MB together. Use fewer or smaller ones.",
                MAX_WRITE_BYTES >> 20
            )));
        }
    }

    // From the end, so the places before it stay right...
    for at in in_html.into_iter().rev() {
        let picture = &drawn[&page[at.clone()]];
        page.replace_range(at, picture);
    }

    for (number, path) in named.iter().enumerate() {
        page = page.replace(
            &format!("src=\"{}\"", place_of(number)),
            &format!("src=\"{}\"", drawn[path]),
        );
    }

    Ok(page)
}

async fn draw(nano: &Nano, sandbox: &Sandbox, path: &str) -> laravel::Result<String> {
    let explain = |error: laravel::Error| refused(format!("The picture {path} can't go into the PDF: {error}"));
    let bytes = sandbox
        .read_file(
            &nano.sandbox,
            path.strip_prefix(WORKSPACE).unwrap_or(path),
            pictures::MAX_BYTES,
        )
        .await?;
    let picture = pictures::redraw(bytes).await.map_err(explain)?;

    Ok(format!(
        "data:{};base64,{}",
        picture.media_type,
        BASE64_STANDARD.encode(&picture.bytes)
    ))
}

/// Where the tags and styles of a page are, in order. Everything else is text that people read.
fn markup(page: &str) -> Vec<Range<usize>> {
    const STYLE: &str = "<style";
    const STYLE_ENDS: &str = "</style";

    let is_at = |at: usize, what: &str| {
        page.get(at..at + what.len())
            .is_some_and(|found| found.eq_ignore_ascii_case(what))
    };
    let mut found = Vec::new();
    let mut at = 0;

    while let Some(next) = page[at..].find('<') {
        let start = at + next;
        let rest = &page[start..];

        if rest.starts_with("<!--") {
            at = rest.find("-->").map_or(page.len(), |end| start + end);
            continue;
        }

        if !rest[1..].starts_with(|char: char| char.is_ascii_alphabetic()) {
            at = start + 1;
            continue;
        }

        let mut quote = None;
        let end = rest.find(|char: char| match quote {
            Some(open) => {
                if char == open {
                    quote = None;
                }

                false
            }
            None => {
                if matches!(char, '"' | '\'') {
                    quote = Some(char);
                }

                char == '>'
            }
        });
        at = end.map_or(page.len(), |end| start + end + 1);

        if is_at(start, STYLE) {
            at = page[at..]
                .match_indices("</")
                .map(|(end, _)| at + end)
                .find(|end| is_at(*end, STYLE_ENDS))
                .unwrap_or(page.len());
        }

        found.push(start..at);
    }

    found
}

/// HTML that can't send the browser to another page, such as a file outside the workspace, which would be printed
/// instead. An attribute's name can't have its hyphen written like this, and where people read it, it's still one.
fn staying_put(html: &str) -> String {
    const ATTRIBUTE: &str = "http-equiv";

    let mut safe = String::with_capacity(html.len());
    let mut rest = html;
    let lower = html.to_ascii_lowercase();

    while let Some(at) = lower[html.len() - rest.len()..].find(ATTRIBUTE) {
        let hyphen = at + "http".len();
        safe.push_str(&rest[..hyphen]);
        safe.push_str("&#45;");
        safe.push_str(&rest[hyphen + 1..at + ATTRIBUTE.len()]);
        rest = &rest[at + ATTRIBUTE.len()..];
    }

    safe + rest
}

fn start(title: &str) -> String {
    format!("{NOTHING_LOADS}<title>{}</title>{LOOK}", escaped(title.trim()))
}

fn name_of(path: &str) -> String {
    let name = Path::new(path).file_stem().unwrap_or_default();

    name.to_string_lossy().into_owned()
}

fn escaped(text: &str) -> String {
    text.replace('&', "&amp;").replace('<', "&lt;").replace('>', "&gt;")
}

fn refused(why: String) -> laravel::Error {
    laravel::abort_with(422, why)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn markdown_becomes_a_page() {
        let Sheet { html, pictures } = sheet(
            "book/one.md",
            "# The *first* & last\n\nHi [there](https://a.test).\n\n| a | b |\n|---|---|\n| 1 | 2 |\n\n\
             ![A map](img/a%20map.png) ![Up](../b.png) ![Whole](/workspace/c.png) ![Web](https://a.test/d.png)",
        );

        assert!(html.starts_with(NOTHING_LOADS));
        assert!(html.contains("<title>The first &amp; last</title>"), "{html}");
        assert!(html.contains("<h1>The <em>first</em> &amp; last</h1>"), "{html}");
        assert!(html.contains("<td>1</td>"), "{html}");
        assert!(html.contains("src=\"nanocrew-picture:2\""), "{html}");
        assert_eq!(pictures, ["book/img/a map.png", "b.png", "/workspace/c.png"]);
    }

    #[test]
    fn plain_text_stays_as_it_is() {
        let html = sheet("notes/a.txt", "1 < 2\n  # no heading").html;

        assert!(html.contains("<title>a</title>"));
        assert!(
            html.ends_with("<pre class=\"plain\">1 &lt; 2\n  # no heading</pre>"),
            "{html}"
        );
    }

    #[test]
    fn a_file_cant_go_to_another_page() {
        let away = "é<META HTTP-Equiv=refresh content='0;url=file:///etc/passwd'><p>http-equiv";

        for path in ["a.html", "a.md"] {
            let html = sheet(path, away).html;
            assert!(html.starts_with(NOTHING_LOADS));

            let rest = html[NOTHING_LOADS.len()..].to_ascii_lowercase();
            assert!(
                !rest.contains("http-equiv") && rest.contains("é<meta http&#45;equiv=refresh"),
                "{rest}"
            );
        }
    }

    #[test]
    fn only_markup_names_pictures() {
        let page = r#"<p title="a > b"><img alt='>' src="/workspace/1.png">
            <pre>savefig("/workspace/2.png")</pre> 1 < 2 <!-- <img src="/workspace/3.png"> -->
            <STYLE>p { background: url(/workspace/4.png) }</STYLE> url(/workspace/5.png)
            <svg><image href=/workspace/6.png /></svg>"#;
        let found: Vec<_> = markup(page).into_iter().map(|at| &page[at]).collect();
        let has = |number: u8| {
            let name = format!("/workspace/{number}.png");

            found.iter().any(|markup| markup.contains(&name))
        };

        assert_eq!([1, 2, 3, 4, 5, 6].map(has), [true, false, false, true, false, true]);
        assert_eq!(markup("<p x='"), vec![0..6]);
    }

    #[test]
    fn a_picture_is_found_however_its_address_is_written() {
        for (address, place) in [
            ("img/caf%C3%A9%20%281%29.png", "a/img/café (1).png"),
            ("one.png?v=2#top", "a/one.png"),
            ("100%.png", "a/100%.png"),
        ] {
            assert_eq!(beside("a/b.md", address).as_deref(), Some(place));
        }
    }

    #[test]
    fn the_pdf_is_named_after_its_file() {
        for (path, name) in [
            ("a/book.md", "a/book.pdf"),
            ("book.v2.html", "book.v2.pdf"),
            ("a.b/README", "a.b/README.pdf"),
            (".notes", ".notes.pdf"),
        ] {
            assert_eq!(named_after(path), name);
        }
    }
}
