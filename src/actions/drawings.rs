//! Which drawings can't be shown.
//!
//! A few hundred characters of SVG can stand for millions of shapes, and whoever opens it would wait for all of
//! them. `count` finds those when a nano makes one, so it can make a simpler one. All others just show.

use std::collections::HashMap;

use roxmltree::{Document, Error, Node};

/// What costs more than this many plain shapes can't be kept.
const MOST: u64 = 10_000;

/// What makes up for as many shapes as a filter does.
const FILTER: u64 = 200;

const MAX_ATTRIBUTES: usize = 100;
const MAX_NAMESPACES: usize = 50;

/// Whether a browser can show it. One that can't is from before drawings were counted, or from a changed backup.
pub fn can_show(source: &str) -> bool {
    parse(source).is_ok_and(|document| count(&document).is_ok())
}

/// Read it, or say why it can't be read. Nothing here takes longer than its length explains.
pub fn parse(source: &str) -> Result<Document<'_>, String> {
    check_attributes(source)?;

    // The parser copies all those of the elements around it for each new one...
    if source.matches("xmlns").count() > MAX_NAMESPACES {
        return Err(format!(
            "A drawing can't declare more than {MAX_NAMESPACES} namespaces."
        ));
    }

    Document::parse(source).map_err(|error| match error {
        Error::DtdDetected => "Leave out the DOCTYPE. A drawing can't have one.".to_owned(),
        error => format!("That isn't well-formed XML, so browsers don't show it: {error}."),
    })
}

/// The parser compares each attribute with all others of its element, so there can't be thousands.
fn check_attributes(source: &str) -> Result<(), String> {
    let mut count = 0;
    let mut quote = None;
    let mut is_inside = false;

    for byte in source.bytes() {
        match byte {
            // Never part of a value, so whatever came before, this starts something new...
            b'<' => (count, quote, is_inside) = (0, None, true),
            _ if quote == Some(byte) => quote = None,
            b'>' if quote.is_none() => is_inside = false,
            b'"' | b'\'' if quote.is_none() && is_inside => {
                quote = Some(byte);
                count += 1;
            }
            _ => {}
        }

        if count > MAX_ATTRIBUTES {
            return Err(format!("An element can't have more than {MAX_ATTRIBUTES} attributes."));
        }
    }

    Ok(())
}

/// How one element draws another one.
#[derive(Clone, Copy, PartialEq, Eq)]
enum By {
    Use,
    Clip,
    Gradient,
}

/// What an element and everything in it draw, as far as it can be counted.
#[derive(Clone, Copy, Default)]
struct Sum {
    shapes: u64,
    cost: u64,
}

enum State {
    Counting,
    Counted(Sum),
}

/// About how many shapes it comes to when everything that refers to something else draws it again, or why it
/// can't be kept. It looks at each element once, whatever they stand for.
pub fn count(document: &Document) -> Result<u64, String> {
    let nodes = || document.descendants().filter(Node::is_element);
    let mut by_id = HashMap::new();

    for node in nodes() {
        // Browsers take the first one too...
        if let Some(id) = node.attribute("id") {
            by_id.entry(id).or_insert(node);
        }
    }

    let links: HashMap<_, _> = nodes().map(|node| (node.id(), links_of(node, &by_id))).collect();
    let root = document.root_element();
    let mut states = HashMap::new();
    // Not a function that calls itself, because a drawing can be very deep...
    let mut open = vec![root];

    while let Some(&node) = open.last() {
        let children = || node.children().filter(Node::is_element);
        let links = &links[&node.id()];

        match states.get(&node.id()) {
            Some(State::Counted(_)) => {
                open.pop();
            }
            Some(State::Counting) => {
                let counted = |node: Node| match states.get(&node.id()) {
                    Some(State::Counted(sum)) => *sum,
                    _ => Sum::default(),
                };
                let mut sum = Sum { shapes: 1, cost: 1 };
                let inside = links.iter().filter(|(_, by)| *by == By::Use).map(|(target, _)| *target);

                for part in children().chain(inside).map(counted) {
                    sum.shapes = sum.shapes.saturating_add(part.shapes);
                    sum.cost = sum.cost.saturating_add(part.cost);
                }

                for (target, by) in links {
                    let each = match target.tag_name().name() {
                        "filter" => target.children().filter(Node::is_element).count() as u64 * FILTER,
                        "linearGradient" | "radialGradient" => 0,
                        _ => counted(*target).cost,
                    };
                    let times = match by {
                        By::Use => 0,
                        By::Clip => 1,
                        // Every shape in it inherits those...
                        By::Gradient => sum.shapes,
                    };

                    sum.cost = sum.cost.saturating_add(each.saturating_mul(times));
                }

                states.insert(node.id(), State::Counted(sum));
                open.pop();
            }
            None => {
                states.insert(node.id(), State::Counting);

                for next in children().chain(links.iter().map(|(target, _)| *target)) {
                    match states.get(&next.id()) {
                        Some(State::Counting) => {
                            return Err(format!(
                                "<{}> refers to something that it's part of itself, so it would never end.",
                                node.tag_name().name()
                            ));
                        }
                        Some(State::Counted(_)) => {}
                        None => open.push(next),
                    }
                }
            }
        }
    }

    match states.get(&root.id()) {
        Some(State::Counted(sum)) if sum.cost <= MOST => Ok(sum.cost),
        _ => Err(format!(
            "That's too much for a browser to draw: it comes to more than {MOST} shapes, counting every \
             <use>, pattern, marker, mask and filter as often as it's drawn. Make it simpler."
        )),
    }
}

/// What an element refers to, in its attributes and its `style`.
fn links_of<'a, 'input>(
    node: Node<'a, 'input>,
    by_id: &HashMap<&str, Node<'a, 'input>>,
) -> Vec<(Node<'a, 'input>, By)> {
    let mut links = Vec::new();
    let name = node.tag_name().name();

    for attribute in node.attributes() {
        let (key, value) = (attribute.name(), attribute.value());

        // A link and what moves something name it without drawing it...
        if key == "href" && !name.starts_with("animate") && !matches!(name, "a" | "set" | "mpath") {
            links.extend(value.trim().strip_prefix('#').map(|id| (id, By::Use)));
        }

        for (before, after) in value.match_indices("url(").map(|(at, _)| value.split_at(at)) {
            let id = after[4..].split(')').next().unwrap_or_default();
            let property = if key == "style" {
                before
                    .rsplit(';')
                    .next()
                    .and_then(|part| part.split(':').next())
                    .unwrap_or_default()
            } else {
                key
            };
            let by = match property.trim() {
                "filter" | "mask" | "clip-path" => By::Clip,
                _ => By::Gradient,
            };

            links.extend(id.trim().trim_matches(['"', '\'']).strip_prefix('#').map(|id| (id, by)));
        }
    }

    links
        .into_iter()
        .filter_map(|(id, by)| Some((*by_id.get(id)?, by)))
        .collect()
}

#[cfg(test)]
mod tests {
    use std::time::{Duration, Instant};

    use super::*;

    const SVG: &str = "http://www.w3.org/2000/svg";

    fn svg(inside: &str) -> String {
        format!("<svg xmlns=\"{SVG}\" viewBox=\"0 0 800 600\">{inside}</svg>")
    }

    fn many(count: usize, one: impl Fn(usize) -> String) -> String {
        (0..count).fold(String::new(), |all, at| all + &one(at))
    }

    /// Each group holds two of the one before.
    fn doubled(levels: usize) -> String {
        let groups = many(levels, |at| {
            format!("<g id='a{}'><use href='#a{at}'/><use href='#a{at}'/></g>", at + 1)
        });

        format!("<path id='a0' d='M0 0h9'/>{groups}")
    }

    #[test]
    fn what_nanos_draw_shows() {
        for typical in [
            "<style>@keyframes a{to{fill:red}} g > path:not(.b){animation:a 1s infinite}</style><g><path d='M0 0h9'/></g>",
            "<filter id='f'><feGaussianBlur stdDeviation='4'/><feOffset dy='2'/></filter><g filter='url(#f)'><rect/></g>",
            "<pattern id='p' width='9' height='9'><path d='M0 0h9'/></pattern><rect width='900' fill='url(#p)'/>",
            "<mask id='m'><circle r='9'/></mask><image mask='url(#m)' href='data:image/png;base64,AA=='/>",
            "<circle r='9'><animate attributeName='r' values='0;9' dur='1s'/></circle><foreignObject/>",
            &doubled(8),
        ] {
            assert!(can_show(&svg(typical)), "{typical}");
        }
    }

    #[test]
    fn the_worst_ones_can_not_be_kept() {
        let refused = |inside: &str| count(&parse(&svg(inside)).expect("well-formed XML")).is_err();
        let nested = |tag: &str, by: &str| {
            let levels = many(20, |at| {
                let shape = format!("<rect {by}='url(#a{at})'/>");
                format!("<{tag} id='a{}'>{shape}{shape}</{tag}>", at + 1)
            });

            format!("<{tag} id='a0'><path d='M0 0h9'/></{tag}>{levels}<rect {by}='url(#a20)'/>")
        };

        for hostile in [
            doubled(26),
            doubled(1_000),
            nested("pattern", "fill"),
            nested("pattern", "style='x:1' stroke"),
            nested("mask", "mask"),
            nested("clipPath", "clip-path"),
            nested("marker", "marker-end"),
            format!(
                "<filter id='f'>{}</filter><rect filter='url(#f)'/>",
                "<feFlood/>".repeat(100)
            ),
            "<g id='a'><use href='#a'/></g>".to_owned(),
            "<pattern id='a'><path fill='url(#a)' d='M0 0h9'/></pattern><path fill='url(#a)'/>".to_owned(),
        ] {
            assert!(refused(&hostile), "{}", &hostile[..hostile.len().min(300)]);
        }

        assert!(!refused(&doubled(8)));
        assert!(!refused("<rect id='a'><animate href='#a' attributeName='x'/></rect>"));
        assert!(!can_show(&svg(&doubled(26))));
    }

    #[test]
    fn looking_at_one_is_quick_whatever_it_stands_for() {
        let attributes = many(20_000, |at| format!(" a{at}=''"));
        let quotes = "font-family:'a';".repeat(200);
        assert!(parse(&svg(&format!("<style>{quotes}</style>"))).is_ok());
        let begun = Instant::now();

        assert!(parse(&svg(&format!("<g{attributes}/>"))).is_err());
        // An apostrophe in a comment hides nothing...
        assert!(parse(&svg(&format!("<!-- don't --><g{attributes}/>"))).is_err());
        let named = many(7_000, |at| format!("<g xmlns:a{at}='b{at}'>"));
        assert!(parse(&svg(&(named + &"</g>".repeat(7_000)))).is_err());

        for long in [
            many(4_000, |at| format!("<g id='a{at}'><use href='#a{}'/></g>", at + 1)),
            many(990, |at| format!("<use id='a{at}' href='#b'/>")) + "<g id='b'/>",
            "<g>".repeat(25_000) + &"</g>".repeat(25_000),
            "<g>".repeat(900) + &"</g>".repeat(900),
            "<path id='a' fill='url(#a)'/>".repeat(6_000),
        ] {
            let _ = can_show(&svg(&long));
        }

        assert!(begun.elapsed() < Duration::from_secs(20));
    }
}
