//! What everything a nano makes is made of, unless it's a page: Markdown, code, SVG, HTML or the cells of a spreadsheet.

use std::ops::Range;

use crate::actions::{drawings, sheets};
use crate::models::{Block, PageKind};

pub const MAX_BYTES: usize = 200 * 1024;
const MAX_LANGUAGE: usize = 30;

/// How much of a source goes along with a chat, for a card. Half a drawing shows nothing, so that's all of
/// a small one or none of it.
const PREVIEW_CHARS: usize = 600;
const PREVIEW_DRAWING: usize = 10 * 1024;

const SVG: &str = "http://www.w3.org/2000/svg";

/// Where HTML may load scripts from: the well-known places for libraries, the same ones as in Claude. Whatever
/// is here learns that someone opened an artifact, so add none that lets a stranger read who asked it for what.
pub const SCRIPTS: &[&str] = &[
    "https://cdnjs.cloudflare.com",
    "https://cdn.jsdelivr.net/npm/",
    "https://cdn.jsdelivr.net/pyodide/",
    "https://cdn.jsdelivr.net/gh/python-visualization/",
    "https://unpkg.com",
    "https://cdn.tailwindcss.com",
    "https://code.jquery.com",
    "https://cdn.plot.ly",
];
pub const STYLES: &[&str] = &[
    "https://fonts.googleapis.com",
    "https://cdnjs.cloudflare.com",
    "https://cdn.jsdelivr.net/npm/",
    "https://unpkg.com",
];
pub const FONTS: &[&str] = &[
    "https://fonts.gstatic.com",
    "https://cdnjs.cloudflare.com",
    "https://cdn.jsdelivr.net/npm/",
    "https://unpkg.com",
];

/// Where files are on a nano's computer.
const WORKSPACE: &str = "/workspace/";
const PICTURE_ENDINGS: [&str; 5] = [".png", ".jpg", ".jpeg", ".gif", ".webp"];

/// What stands in a source for a picture that's kept with it, before its key. `lib/artifacts.ts` puts the
/// picture there.
const PICTURE: &str = "picture:";
pub const PICTURE_KEY: usize = 32;

/// What to do with a source.
pub enum Rewrite {
    Same,
    Whole(Source),
    Edits(Vec<Replacement>),
}

/// All of a new source.
pub struct Source {
    pub text: String,
    /// Whether it was read from a file on its nano's computer. Nothing says who wrote that, and its nano may not
    /// have looked, so it counts as a stranger's.
    pub is_file: bool,
}

impl From<String> for Source {
    fn from(text: String) -> Self {
        Self { text, is_file: false }
    }
}

pub struct Replacement {
    pub find: String,
    pub replace: String,
}

/// Browsers show nothing of a drawing with a line break before its XML declaration, and a spreadsheet has each row
/// on a line.
pub fn tidy(kind: PageKind, source: String) -> String {
    match kind {
        PageKind::Drawing => source.trim().to_owned(),
        // What can't be read stays as it is, and `check` says why...
        PageKind::Sheet => sheets::tidy(&source).unwrap_or(source),
        PageKind::Page | PageKind::Document | PageKind::Code | PageKind::Html => source,
    }
}

/// Whether it can be kept, or what its nano should do about it.
pub fn check(kind: PageKind, source: &str) -> Result<(), String> {
    if source.trim().is_empty() {
        return Err("The source is empty.".to_owned());
    }

    if source.len() > MAX_BYTES {
        return Err(format!(
            "That's too long. An artifact holds up to {} KB. Split it up.",
            MAX_BYTES / 1024
        ));
    }

    if source.contains('\0') {
        return Err("There's a NUL character in it, which isn't text.".to_owned());
    }

    match kind {
        PageKind::Drawing => check_drawing(source),
        PageKind::Sheet => sheets::check(source),
        PageKind::Page | PageKind::Document | PageKind::Code | PageKind::Html => Ok(()),
    }
}

/// Browsers show nothing of a drawing with a mistake in it, so its nano has to know. That it's only ever
/// shown as an image is why it can't do anything, and that it's counted is why it can't freeze a browser.
fn check_drawing(source: &str) -> Result<(), String> {
    let document = drawings::parse(source)?;
    let root = document.root_element().tag_name();

    if root.name() != "svg" || root.namespace() != Some(SVG) {
        return Err(format!(
            "A drawing is one <svg xmlns=\"{SVG}\"> element, with everything in it."
        ));
    }

    drawings::count(&document).map(|_| ())
}

/// Whether HTML counts on a script or a stylesheet from a site that the frame doesn't load any from.
pub fn needs_other_sites(source: &str) -> bool {
    let source = source.to_ascii_lowercase();
    let has = |tag: &str, attribute: &str, needs: &str, allowed: &[&str]| {
        source
            .split(tag)
            .skip(1)
            .filter_map(|rest| rest.split('>').next())
            .filter(|tag| tag.contains(needs))
            .filter_map(|tag| tag.split_once(attribute))
            .map(|(_, address)| address.trim_start_matches(['"', '\'', ' ']))
            .any(|address| {
                ["https:", "http:", "//"].iter().any(|start| address.starts_with(start))
                    && !allowed.iter().any(|site| is_at(address, site))
            })
    };

    has("<script", "src=", "", SCRIPTS) || has("<link", "href=", "stylesheet", STYLES)
}

/// Whether HTML names one of the places that libraries and fonts load from.
pub fn uses_libraries(source: &str) -> bool {
    [SCRIPTS, STYLES, FONTS]
        .into_iter()
        .flatten()
        .any(|site| source.contains(site))
}

fn is_at(address: &str, site: &str) -> bool {
    address
        .strip_prefix(site)
        .is_some_and(|rest| site.ends_with('/') || rest.starts_with('/'))
}

/// Where HTML names a picture on its nano's computer, by its whole path in quotes or in a CSS `url()`.
pub fn workspace_pictures(source: &str) -> Vec<Range<usize>> {
    source
        .match_indices(WORKSPACE)
        .filter_map(|(start, _)| {
            let before = source[..start].chars().next_back()?;
            let rest = &source[start..];
            let end = match before {
                '"' | '\'' | '`' => rest.find(before)?,
                '(' => rest.find(')')?,
                '=' => rest.find(|char: char| char.is_whitespace() || char == '>')?,
                _ => return None,
            };
            let path = rest[..end].to_ascii_lowercase();
            let is_picture = !path.contains('\n') && PICTURE_ENDINGS.iter().any(|ending| path.ends_with(ending));

            is_picture.then_some(start..start + end)
        })
        .collect()
}

/// Such a path, as the workspace knows it.
pub fn in_workspace(path: &str) -> &str {
    path.strip_prefix(WORKSPACE).unwrap_or(path)
}

/// Whether HTML still names a file on its nano's computer, which nobody's browser can get to.
pub fn needs_workspace(source: &str) -> bool {
    let named = source
        .match_indices(WORKSPACE)
        .filter(|(start, _)| source[..*start].ends_with(['"', '\'', '`', '(', '=']));

    named.count() > workspace_pictures(source).len()
}

/// What stands for a kept picture.
pub fn picture(key: &str) -> String {
    format!("{PICTURE}{key}")
}

/// The keys of the kept pictures in a source, each once.
pub fn picture_keys(source: &str) -> Vec<String> {
    let mut keys: Vec<String> = source
        .match_indices(PICTURE)
        .filter_map(|(start, _)| {
            let rest = &source[start + PICTURE.len()..];
            let end = rest
                .find(|char: char| !char.is_ascii_alphanumeric())
                .unwrap_or(rest.len());

            (end == PICTURE_KEY).then(|| rest[..end].to_owned())
        })
        .collect();

    keys.sort_unstable();
    keys.dedup();
    keys
}

/// What code is written in, as people and the highlighter would call it.
pub fn language(kind: PageKind, language: Option<&str>) -> Result<Option<String>, String> {
    let language = language.map(str::trim).filter(|language| !language.is_empty());

    let Some(language) = language.filter(|_| kind == PageKind::Code) else {
        return Ok(None);
    };

    let is_plain = |char: char| char.is_ascii_alphanumeric() || "+#-._ ".contains(char);

    if language.len() > MAX_LANGUAGE || !language.chars().all(is_plain) {
        return Err("Give the language by its plain name, such as python.".to_owned());
    }

    Ok(Some(language.to_lowercase()))
}

/// Make changes one after the other. Each has to name exactly one place, or it might land elsewhere.
pub fn edit(mut source: String, edits: &[Replacement]) -> Result<String, String> {
    if edits.is_empty() {
        return Err("Say what to change in `edits`.".to_owned());
    }

    for (index, Replacement { find, replace }) in edits.iter().enumerate() {
        let explain = |reason: &str| format!("Edit {}: {reason} Nothing was saved.", index + 1);
        let first = find.chars().next().ok_or_else(|| explain("`find` is empty."))?;
        let at = source
            .find(find.as_str())
            .ok_or_else(|| explain("That text isn't there. Copy it exactly from look_at_page."))?;

        // One that overlaps itself is there twice too...
        if source[at + first.len_utf8()..].contains(find.as_str()) {
            return Err(explain("That text is there more than once. Include more around it."));
        }

        source.replace_range(at..at + find.len(), replace);

        // Later edits may shorten it again, but it can't grow without end until then...
        if source.len() > MAX_BYTES * 2 {
            return Err(explain("That gets too long."));
        }
    }

    Ok(source)
}

/// The start of it, as the one text of a preview.
pub fn preview(kind: PageKind, source: &str) -> Vec<Block> {
    let text = match kind {
        PageKind::Drawing if source.len() > PREVIEW_DRAWING || !drawings::can_show(source) => {
            return Vec::new();
        }
        PageKind::Drawing => source.to_owned(),
        // It may run scripts, which waits until someone opens it, and its code tells people little...
        PageKind::Html => return Vec::new(),
        PageKind::Sheet => return sheets::preview(source),
        PageKind::Page | PageKind::Document | PageKind::Code => source.chars().take(PREVIEW_CHARS).collect(),
    };

    vec![Block::Text { text }]
}

#[cfg(test)]
mod tests {
    use super::*;

    fn replacement(find: &str, replace: &str) -> Replacement {
        Replacement {
            find: find.to_owned(),
            replace: replace.to_owned(),
        }
    }

    #[test]
    fn an_edit_needs_exactly_one_place() {
        let edit = |find, replace| edit("one two two aaa".to_owned(), &[replacement(find, replace)]);

        assert_eq!(edit("one", "1").as_deref(), Ok("1 two two aaa"));
        assert_eq!(edit("two two", "2").as_deref(), Ok("one 2 aaa"));
        assert!(edit("two", "2").expect_err("twice").contains("more than once"));
        assert!(edit("aa", "b").expect_err("overlaps").contains("more than once"));
        assert!(edit("three", "3").expect_err("missing").contains("isn't there"));
        assert!(edit("", "3").expect_err("empty").contains("empty"));
    }

    #[test]
    fn edits_go_one_after_the_other() {
        let edits = [replacement("a", "b c"), replacement("c", "é"), replacement("é", "")];

        assert_eq!(edit("a".to_owned(), &edits).as_deref(), Ok("b "));
        assert!(edit("a".to_owned(), &[]).is_err());

        let grows = [replacement("a", &"b".repeat(MAX_BYTES * 3))];
        assert!(edit("a".to_owned(), &grows).is_err());
    }

    #[test]
    fn a_drawing_has_to_be_one_that_browsers_show() {
        let check = |source: &str| check(PageKind::Drawing, source);
        let svg = |inside: &str| format!("<svg xmlns=\"{SVG}\" viewBox=\"0 0 9 9\">{inside}</svg>");

        assert_eq!(check(&svg("<path d='M0 0h9'/>")), Ok(()));
        let spaced = format!("\n<?xml version=\"1.0\"?>\n{}\n", svg(""));
        assert!(check(&spaced).is_err());
        assert_eq!(check(&tidy(PageKind::Drawing, spaced)), Ok(()));
        // Nothing in it runs, because it's only shown as an image...
        assert_eq!(check(&svg("<script>alert(1)</script>")), Ok(()));

        for wrong in [
            svg("<path>"),
            svg("<use xlink:href='#a'/>"),
            "<svg/>".to_owned(),
            "<html xmlns='http://www.w3.org/1999/xhtml'/>".to_owned(),
            "A cup of tea".to_owned(),
            format!(
                "<!DOCTYPE svg [<!ENTITY a \"aaaa\"><!ENTITY b \"&a;&a;\">]>{}",
                svg("&b;")
            ),
            format!("<!DOCTYPE svg>{}", svg("")),
        ] {
            assert!(check(&wrong).is_err(), "{wrong}");
        }
    }

    #[test]
    fn html_that_needs_another_site_is_found() {
        for needs in [
            "<SCRIPT src='https://cdn.test/a.js'></SCRIPT>",
            "<link rel=stylesheet href=//fonts.test/a.css>",
            // Only looks like one of them, or is in a part of one where anyone can put files...
            "<script src='https://unpkg.com.evil.test/a.js'></script>",
            "<script src='https://cdn.jsdelivr.net/gh/someone/a.js'></script>",
            "<script src='//unpkg.com/a.js'></script>",
        ] {
            assert!(needs_other_sites(needs), "{needs}");
        }

        for alone in [
            "<script>const a = 'https://a.test';</script>",
            "<link rel=icon href=https://a.test/a.png><a href=https://a.test>a</a>",
            "<script src='data:text/javascript,1'></script>",
            "<script src=\"https://cdnjs.cloudflare.com/ajax/libs/Chart.js/4.4.1/chart.umd.js\"></script>",
            "<script type=module src=https://cdn.jsdelivr.net/npm/three@0.170.0/build/three.module.js></script>",
            "<link href='https://fonts.googleapis.com/css2?family=Inter' rel='stylesheet'>",
        ] {
            assert!(!needs_other_sites(alone), "{alone}");
        }
    }

    #[test]
    fn pictures_on_the_computer_are_found() {
        let source = "<img src=\"/workspace/a b.PNG\"><img src=/workspace/c.jpg><p style='background: \
                      url(/workspace/d/é.webp)'><script>load('/workspace/e.gif')</script>";
        let found: Vec<_> = workspace_pictures(source)
            .into_iter()
            .map(|at| in_workspace(&source[at]))
            .collect();
        assert_eq!(found, ["a b.PNG", "c.jpg", "d/é.webp", "e.gif"]);
        assert!(!needs_workspace(source));

        for other in [
            "<video src='/workspace/a.mp4'>",
            "<img src='/workspace/a.svg'>",
            "<img srcset='/workspace/a.png 1x, /workspace/b.png 2x'>",
        ] {
            assert!(workspace_pictures(other).is_empty(), "{other}");
            assert!(needs_workspace(other), "{other}");
        }

        // Words about a file are only words...
        let words = "<p>It's in /workspace/a.png</p>";
        assert!(workspace_pictures(words).is_empty() && !needs_workspace(words));
    }

    #[test]
    fn kept_pictures_are_found_by_their_keys() {
        let key = "a1".repeat(PICTURE_KEY / 2);
        let source = format!("<img src='{0}'><img src={0}><p>picture:short {0}b", picture(&key));

        assert_eq!(picture_keys(&source), [key]);
    }

    #[test]
    fn a_very_deep_drawing_does_no_harm() {
        let depth = MAX_BYTES / 7 - 20;
        let deep = format!(
            "<svg xmlns=\"{SVG}\">{}{}</svg>",
            "<g>".repeat(depth),
            "</g>".repeat(depth)
        );

        assert!(deep.len() <= MAX_BYTES);
        // Whether it's fine or refused, it mustn't use up the stack...
        let _ = check(PageKind::Drawing, &deep);
    }

    #[test]
    fn only_code_has_a_language_and_only_a_plain_one() {
        let of = |name| language(PageKind::Code, Some(name));

        assert_eq!(of(" C++ "), Ok(Some("c++".to_owned())));
        assert_eq!(of(""), Ok(None));
        assert!(of("<b>python</b>").is_err());
        assert!(of(&"a".repeat(MAX_LANGUAGE + 1)).is_err());
        assert_eq!(language(PageKind::Document, Some("python")), Ok(None));
    }

    #[test]
    fn a_source_is_text_of_a_certain_length() {
        assert!(check(PageKind::Code, " \n").is_err());
        assert!(check(PageKind::Code, "a\0b").is_err());
        assert!(check(PageKind::Code, &"a".repeat(MAX_BYTES + 1)).is_err());
        assert_eq!(check(PageKind::Code, &"a".repeat(MAX_BYTES)), Ok(()));
    }
}
