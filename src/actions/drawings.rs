//! What it costs a browser to show a drawing. A few hundred characters of SVG can stand for millions of
//! shapes, and whoever opens the chat would wait for all of them.

use std::collections::HashMap;
use std::io::Cursor;

use base64::Engine;
use base64::engine::general_purpose::STANDARD;
use image::ImageReader;
use roxmltree::{Document, Error, Node};
use serde::Serialize;

const SVG: &str = "http://www.w3.org/2000/svg";
const XLINK: &str = "http://www.w3.org/1999/xlink";

/// All of this is counted in plain shapes. One that costs more than `MOST` can't be kept, and one that costs
/// more than `EASY` waits until someone asks for it.
const MOST: u64 = 10_000;
const EASY: u64 = 1_000;

/// One step of a filter, which goes over every pixel.
const FILTER: u64 = 200;
/// Something that's drawn on a layer of its own first.
const LAYER: u64 = 20;
/// How many dashes make up for another shape. A line can have a million.
const DASHES: f64 = 500.0;
/// How many numbers in a path make up for another shape.
const POINTS: u64 = 20;
/// What puts a group on a layer of its own.
const LAYERED: [&str; 6] = [
    "opacity",
    "clip-path",
    "mask",
    "mix-blend-mode",
    "isolation",
    "will-change",
];
const MAX_ATTRIBUTES: usize = 100;
const MAX_PIXELS: u64 = 16_000_000;

/// Whether a browser may draw it.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum Drawing {
    /// As soon as someone opens it.
    Easy,
    /// Only when someone asks for it, because it takes a while.
    Slow,
    /// Never. It's from before drawings were counted, or from a changed backup.
    TooMuch,
}

impl Drawing {
    pub fn of(source: &str) -> Self {
        match parse(source).and_then(|document| count(&document)) {
            Ok(cost) if cost <= EASY => Self::Easy,
            Ok(_) => Self::Slow,
            Err(_) => Self::TooMuch,
        }
    }
}

/// Read it, or say why it can't be read. Nothing here takes longer than its length explains.
pub fn parse(source: &str) -> Result<Document<'_>, String> {
    check_attributes(source)?;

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

/// What an element and everything in it come to.
#[derive(Clone, Copy, Default)]
struct Sum {
    shapes: u64,
    points: u64,
    cost: u64,
}

/// How often what an element refers to is drawn.
enum Times {
    /// In place of the element.
    Inside,
    Once,
    /// For every shape in it, because those inherit it.
    PerShape,
    /// For every corner of every shape in it.
    PerPoint,
}

struct Link<'a> {
    id: &'a str,
    times: Times,
}

#[derive(Default)]
struct Own<'a> {
    sum: Sum,
    links: Vec<Link<'a>>,
    /// The shortest dashes that it, and everything in it, may be drawn with.
    dashes: Option<f64>,
    /// Whether it's a group. Of a `<style>`, whether it could put groups on layers of their own.
    holds_others: bool,
    /// The largest number in it, so no line in it is longer than that from one corner to the next.
    reach: f64,
}

enum State {
    Counting,
    Counted(Sum),
}

/// How many plain shapes it comes to, or why it can't be kept. It looks at each element once, whatever
/// they stand for.
pub fn count(document: &Document) -> Result<u64, String> {
    let mut by_id = HashMap::new();
    let mut owns = HashMap::new();

    for node in document.descendants() {
        if node.is_pi() {
            return Err("Leave out processing instructions, such as <?xml-stylesheet?>.".to_owned());
        }

        if node.is_element() {
            owns.insert(node.id(), read(node)?);

            // Browsers take the first one too...
            if let Some(id) = node.attribute("id") {
                by_id.entry(id).or_insert(node);
            }
        }
    }

    let root = document.root_element();
    let styles = read_styles(document, &by_id)?;

    if let Some(root) = owns.get_mut(&root.id()) {
        root.dashes = shorter(root.dashes, styles.dashes);
    }

    // It may be meant for one group, but any of them could match...
    if styles.holds_others {
        owns.values_mut()
            .filter(|own| own.holds_others)
            .for_each(|own| own.charge(LAYER));
    }

    let reach = owns.values().map(|own| own.reach).fold(styles.reach, f64::max);
    let mut states = HashMap::new();
    // Not a function that calls itself, because a drawing can be very deep...
    let mut open = vec![root];

    while let Some(&node) = open.last() {
        let Own { sum, links, dashes, .. } = &owns[&node.id()];
        let targets = || links.iter().filter_map(|link| by_id.get(link.id).copied());
        let children = || node.children().filter(Node::is_element);

        match states.get(&node.id()) {
            Some(State::Counted(_)) => {
                open.pop();
            }
            Some(State::Counting) => {
                let counted = |node: Node| match states.get(&node.id()) {
                    Some(State::Counted(sum)) => *sum,
                    _ => Sum::default(),
                };
                let mut sum = *sum;

                for part in children().map(counted) {
                    sum.add(part);
                }

                for link in links {
                    if let Some(target) = by_id.get(link.id) {
                        sum.draw(&link.times, *target, counted(*target));
                    }
                }

                if let Some(length) = dashes {
                    sum.dash(*length, reach);
                }

                states.insert(node.id(), State::Counted(sum));
                open.pop();
            }
            None => {
                states.insert(node.id(), State::Counting);

                for next in children().chain(targets()) {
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

impl Sum {
    fn add(&mut self, other: Self) {
        self.shapes = self.shapes.saturating_add(other.shapes);
        self.points = self.points.saturating_add(other.points);
        self.cost = self.cost.saturating_add(other.cost);
    }

    #[expect(
        clippy::cast_precision_loss,
        clippy::cast_possible_truncation,
        clippy::cast_sign_loss
    )]
    fn dash(&mut self, length: f64, reach: f64) {
        // A rectangle and a circle have a few corners that nobody wrote down...
        let corners = self.points.saturating_add(self.shapes.saturating_mul(4)) as f64;

        // Too large a number becomes the largest there is...
        self.cost = self.cost.saturating_add((corners * reach / length / DASHES) as u64);
    }

    fn draw(&mut self, times: &Times, target: Node, sum: Self) {
        let each = match target.tag_name().name() {
            "linearGradient" | "radialGradient" => sum.shapes / POINTS,
            "filter" => target
                .children()
                .filter(Node::is_element)
                .map(|step| match step.tag_name().name() {
                    "feMorphology" => FILTER * 5,
                    _ => FILTER,
                })
                .fold(sum.cost, u64::saturating_add),
            _ => sum.cost.saturating_add(LAYER),
        };
        let times = match times {
            Times::Inside => return self.add(sum),
            Times::Once => 1,
            Times::PerShape => self.shapes,
            Times::PerPoint => self.shapes.saturating_add(self.points),
        };

        self.cost = self.cost.saturating_add(each.saturating_mul(times.max(1)));
    }
}

/// What an element is by itself, and what it refers to.
fn read<'a>(node: Node<'a, '_>) -> Result<Own<'a>, String> {
    let name = node.tag_name().name();
    let is_ours = node.tag_name().namespace() == Some(SVG);

    if name == "foreignObject" || node.tag_name().namespace() == Some("http://www.w3.org/1999/xhtml") {
        return Err("Leave out <foreignObject> and HTML. Write words in a drawing with <text>.".to_owned());
    }

    let mut own = Own::default();

    // Drawing programs leave notes of their own, which nothing shows...
    if !is_ours {
        return Ok(own);
    }

    let holds_others = matches!(name, "svg" | "g" | "defs" | "symbol" | "a" | "use" | "switch");
    let moves = matches!(
        name,
        "animate" | "animateTransform" | "animateMotion" | "set" | "discard"
    );

    own.sum.shapes = u64::from(!holds_others);
    own.holds_others = holds_others;

    for attribute in node.attributes() {
        let (key, value) = (attribute.name(), attribute.value());

        match (attribute.namespace(), key) {
            (None | Some(XLINK), "href") if moves => {
                return Err(format!("Put <{name}> inside what it moves, without an href."));
            }
            (None | Some(XLINK), "href") if name != "a" => own.follow(name, value)?,
            (None, "attributeName") if moves => own.animate(value)?,
            // Corners...
            (None, "d" | "points" | "values" | "from" | "to" | "by") => {
                own.measure(value);
                links_in(value)?;
            }
            (None, "style") => own.style(value, holds_others)?,
            (None, _) => own.property(key, value, holds_others)?,
            _ => {}
        }
    }

    if matches!(name, "text" | "tspan" | "textPath") {
        own.sum.points = node
            .children()
            .filter_map(|child| child.text())
            .map(|text| text.len() as u64)
            .sum();
    }

    own.charge(1 + own.sum.points / POINTS);

    Ok(own)
}

impl<'a> Own<'a> {
    fn charge(&mut self, cost: u64) {
        self.sum.cost = self.sum.cost.saturating_add(cost);
    }

    fn measure(&mut self, text: &str) {
        let (count, largest) = numbers(text);

        self.sum.points += count;
        self.reach = self.reach.max(largest);
    }

    fn follow(&mut self, name: &str, address: &'a str) -> Result<(), String> {
        let address = address.trim();

        if let Some(id) = address.strip_prefix('#') {
            self.links.push(Link {
                id: plain_id(id)?,
                times: Times::Inside,
            });
        } else if matches!(name, "image" | "feImage") && address.starts_with("data:") {
            self.charge(LAYER + pixels(address)? / 100_000);
        } else if !address.is_empty() {
            return Err(
                "A drawing can't load anything. Refer to what's in it with href=\"#id\", and put pictures in \
                 as data:image/png;base64."
                    .to_owned(),
            );
        }

        Ok(())
    }

    fn animate(&mut self, what: &str) -> Result<(), String> {
        let what = what.trim();

        if what.ends_with("href")
            || [
                "style",
                "class",
                "filter",
                "mask",
                "clip-path",
                "pathLength",
                "stroke-dasharray",
            ]
            .contains(&what)
        {
            return Err(format!("A drawing can't animate {what}."));
        }

        Ok(())
    }

    fn style(&mut self, style: &'a str, holds_others: bool) -> Result<(), String> {
        check_css(style)?;

        // Something kept under a name can be used by everything inside...
        if style.contains("--") || style.contains("/*") {
            return Err("Put comments and your own CSS properties in <style>, not on an element.".to_owned());
        }

        for (name, value) in style.split(';').filter_map(|part| part.split_once(':')) {
            self.property(name.trim(), value, holds_others)?;
        }

        Ok(())
    }

    /// The same thing can be an attribute or in a style.
    fn property(&mut self, name: &str, value: &'a str, holds_others: bool) -> Result<(), String> {
        let name = name.to_ascii_lowercase();
        let times = || match name.as_str() {
            "filter" | "mask" | "clip-path" => Times::Once,
            "marker" | "marker-mid" => Times::PerPoint,
            _ => Times::PerShape,
        };
        let is_by_itself = matches!(name.as_str(), "filter" | "mask" | "clip-path" | "opacity" | "all");

        if is_by_itself && (value.contains("inherit") || value.contains("var(")) {
            return Err(format!("Give {name} its value right there, without inherit or var()."));
        }

        let links = links_in(value)?;

        if name == "filter" {
            let written = value.matches('(').count().saturating_sub(links.len());
            self.charge(FILTER.saturating_mul(written as u64));
        }

        if holds_others && LAYERED.contains(&name.as_str()) {
            self.charge(LAYER);
        }

        if name == "stroke-dasharray" {
            self.dashes = shorter(self.dashes, dashes(value)?);
        } else {
            // Only paths have more corners than their shape...
            self.reach = self.reach.max(numbers(value).1);
        }

        self.links
            .extend(links.into_iter().map(|id| Link { id, times: times() }));

        Ok(())
    }
}

/// What a `<style>` says goes for every element here, so it can't have what's costly.
fn read_styles(document: &Document, by_id: &HashMap<&str, Node>) -> Result<Own<'static>, String> {
    let mut own = Own::default();

    for style in document.descendants().filter(|node| node.has_tag_name((SVG, "style"))) {
        let css: String = style.children().filter_map(|child| child.text()).collect();

        check_css(&css)?;

        let lowercase = css.to_ascii_lowercase();

        for costly in ["filter", "path(", "inherit", "mix-blend-mode", "isolation"] {
            if lowercase.contains(costly) {
                return Err(format!(
                    "Leave {costly} out of <style>. Put it on the element that needs it."
                ));
            }
        }

        own.reach = own.reach.max(numbers(&css).1);

        // Without comments too, which can stand between a name and its colon. What looks like one can also be
        // part of a text, so both count...
        let plain = without_comments(&lowercase);

        for part in [&lowercase, &plain]
            .into_iter()
            .flat_map(|css| css.split(['{', ';', '}']))
        {
            let Some((name, value)) = part.split_once(':') else {
                continue;
            };
            let name = name.trim();

            if name.ends_with("stroke-dasharray") {
                own.dashes = shorter(own.dashes, dashes(value)?);
            }

            own.holds_others |= LAYERED.iter().any(|layered| name.ends_with(layered)) && !name.ends_with("-opacity");
        }

        for id in links_in(&css)? {
            let is_gradient = by_id
                .get(id)
                .is_none_or(|node| matches!(node.tag_name().name(), "linearGradient" | "radialGradient"));

            if !is_gradient {
                return Err(format!(
                    "A <style> can only refer to gradients. Put url(#{id}) on the element that needs it."
                ));
            }
        }
    }

    Ok(own)
}

fn without_comments(css: &str) -> String {
    let mut parts = css.split("/*");
    let first = parts.next().unwrap_or_default().to_owned();

    parts.fold(first, |css, part| {
        css + part.split_once("*/").map_or("", |(_, after)| after)
    })
}

/// What could hide something from the rest here.
fn check_css(css: &str) -> Result<(), String> {
    let lowercase = css.to_ascii_lowercase();

    if ["\\", "data:", "@import"].iter().any(|hides| lowercase.contains(hides)) {
        return Err("Leave out backslashes, data: and @import in styles.".to_owned());
    }

    Ok(())
}

/// Every id in a `url(#id)`.
fn links_in(value: &str) -> Result<Vec<&str>, String> {
    let lowercase = value.to_ascii_lowercase();
    let wrong = || "Refer to something in the drawing as url(#id). Nothing else can go in url().".to_owned();

    lowercase
        .match_indices("url(")
        .map(|(at, found)| {
            let (inside, _) = value[at + found.len()..].split_once(')').ok_or_else(wrong)?;
            let inside = inside.trim().trim_matches(['"', '\'']);

            plain_id(inside.strip_prefix('#').ok_or_else(wrong)?)
        })
        .collect()
}

/// Browsers decode an id that's referred to, so one that looks unknown here could be known there.
fn plain_id(id: &str) -> Result<&str, String> {
    let is_plain = |char: char| char.is_alphanumeric() || "_-.:".contains(char);

    if id.is_empty() || !id.chars().all(is_plain) {
        return Err("Use only letters, digits, - and _ in an id you refer to.".to_owned());
    }

    Ok(id)
}

/// How many numbers and commands there are, which is at least as many as there are corners, and the largest
/// number.
fn numbers(text: &str) -> (u64, f64) {
    let mut count = 0;
    let mut largest: f64 = 0.0;
    let mut rest = text;

    while let Some(first) = rest.chars().next() {
        let length = if first == '#' {
            // A colour...
            rest[1..]
                .find(|char: char| !char.is_ascii_alphanumeric())
                .map_or(rest.len(), |end| end + 1)
        } else if first.is_ascii_digit() || first == '.' {
            let length = number_length(rest.as_bytes());
            count += 1;
            largest = largest.max(rest[..length].parse().unwrap_or(0.0));
            length
        } else {
            count += u64::from(first.is_ascii_alphabetic());
            first.len_utf8()
        };

        rest = &rest[length..];
    }

    (count, largest)
}

/// Where a number ends that isn't followed by a space. "1.5.5" is two of them, and "1e5" is one.
fn number_length(text: &[u8]) -> usize {
    let digits = |from: usize| text[from..].iter().take_while(|byte| byte.is_ascii_digit()).count();
    let mut length = digits(0);

    if text.get(length) == Some(&b'.') {
        length += 1 + digits(length + 1);
    }

    if matches!(text.get(length), Some(b'e' | b'E')) {
        let sign = usize::from(matches!(text.get(length + 1), Some(b'+' | b'-')));
        let exponent = digits((length + 1 + sign).min(text.len()));

        if exponent > 0 {
            length += 1 + sign + exponent;
        }
    }

    length
}

/// How long one round of dashes is, or nothing if the line isn't dashed.
fn dashes(value: &str) -> Result<Option<f64>, String> {
    let value = value.trim().trim_end_matches("!important").trim();

    if matches!(value, "" | "none") {
        return Ok(None);
    }

    let lengths: Option<Vec<f64>> = value
        .split(|char: char| char == ',' || char.is_ascii_whitespace())
        .filter(|part| !part.is_empty())
        .map(|part| part.trim_end_matches("px").parse().ok())
        .collect();
    let length: f64 = lengths
        .ok_or("Give stroke-dasharray plain numbers, such as 4 2.")?
        .iter()
        .sum();

    // Dashes of no length at all are a plain line...
    Ok((length > 0.0).then_some(length))
}

fn shorter(one: Option<f64>, other: Option<f64>) -> Option<f64> {
    match (one, other) {
        (Some(one), Some(other)) => Some(one.min(other)),
        (one, other) => one.or(other),
    }
}

/// How large a picture is that comes with the drawing. A small file can hold a huge one.
fn pixels(address: &str) -> Result<u64, String> {
    let refused = || {
        format!(
            "A picture in a drawing has to be a PNG, JPEG, GIF or WebP as data:image/png;base64, with up to {} \
             megapixels.",
            MAX_PIXELS / 1_000_000
        )
    };
    let (_, encoded) = address.split_once(";base64,").ok_or_else(refused)?;
    let encoded: String = encoded.chars().filter(|char| !char.is_ascii_whitespace()).collect();
    let bytes = STANDARD.decode(encoded).map_err(|_| refused())?;
    let (width, height) = ImageReader::new(Cursor::new(bytes))
        .with_guessed_format()
        .ok()
        .and_then(|reader| reader.into_dimensions().ok())
        .ok_or_else(refused)?;
    let pixels = u64::from(width) * u64::from(height);

    if pixels > MAX_PIXELS {
        return Err(refused());
    }

    Ok(pixels)
}

#[cfg(test)]
mod tests {
    use std::fmt::Write;
    use std::time::{Duration, Instant};

    use super::*;

    fn svg(inside: &str) -> String {
        format!("<svg xmlns=\"{SVG}\" viewBox=\"0 0 800 600\">{inside}</svg>")
    }

    fn cost(inside: &str) -> Result<u64, String> {
        count(&Document::parse(&svg(inside)).expect("well-formed XML"))
    }

    /// Each one holds two of the one before.
    fn doubled(levels: usize, one: impl Fn(usize) -> String) -> String {
        (1..=levels).fold(String::new(), |all, level| all + &one(level))
    }

    #[test]
    fn a_drawing_costs_what_it_stands_for() {
        let twice = |level: usize| {
            let before = level - 1;
            format!("<g id='a{level}'><use href='#a{before}'/><use href='#a{before}'/></g>")
        };
        let uses = |levels| format!("<path id='a0' d='M0 0h9'/>{}", doubled(levels, twice));

        assert!(cost(&uses(3)).expect("few shapes") < 200);
        assert!(cost(&uses(14)).expect_err("too many").contains("too much"));
        assert!(cost(&uses(1_000)).expect_err("too many").contains("too much"));
        assert_eq!(Drawing::of(&svg(&uses(3))), Drawing::Easy);
        assert_eq!(Drawing::of(&svg(&uses(8))), Drawing::Slow);
        assert_eq!(Drawing::of(&svg(&uses(26))), Drawing::TooMuch);
    }

    #[test]
    fn everything_that_is_drawn_more_than_once_counts() {
        let full = "<rect width='800' height='600'";
        let many = |count: usize, one: &str| one.repeat(count);
        let nested = |tag: &str, by: &str| {
            let inner = format!("<{tag} id='a0'><path d='M0 0h9'/></{tag}>");
            inner
                + &doubled(14, |level| {
                    let shape = format!("{full} {by}='url(#a{})'/>", level - 1);
                    format!("<{tag} id='a{level}'>{shape}{shape}</{tag}>")
                })
                + &format!("{full} {by}='url(#a14)'/>")
        };

        for hostile in [
            nested("pattern", "fill"),
            nested("pattern", "style='x:1' stroke"),
            nested("mask", "mask"),
            nested("clipPath", "clip-path"),
            nested("marker", "marker-end"),
            // Every shape in it inherits the pattern...
            format!(
                "<pattern id='p'>{}</pattern><g fill='url(#p)'>{}</g>",
                many(200, "<path d='M0 0h9'/>"),
                many(200, "<path d='M0 0h9'/>")
            ),
            format!(
                "<pattern id='p'>{}</pattern><g style='FILL: URL( \"#p\" )'>{}</g>",
                many(200, "<path d='M0 0h9'/>"),
                many(200, "<path d='M0 0h9'/>")
            ),
            format!(
                "<marker id='m'>{}</marker><path marker-mid='url(#m)' d='M0 0{}'/>",
                many(50, "<path d='M0 0h9'/>"),
                many(1_000, "L9 9")
            ),
            format!(
                "<filter id='f'>{}</filter>{full} filter='url(#f)'/>",
                many(100, "<feGaussianBlur stdDeviation='9'/>")
            ),
            many(100, &format!("{full} filter='blur(9px)'/>")),
            many(100, &format!("{full} style='filter:blur(9px)'/>")),
            many(1_000, "<g opacity='.5'>") + full + "/>" + &many(1_000, "</g>"),
            format!(
                "<style>g{{opacity:.9}}</style>{}{full}/>{}",
                many(600, "<g>"),
                many(600, "</g>")
            ),
            format!(
                "<style>g{{opacity/**/:.9}}</style>{}{full}/>{}",
                many(600, "<g>"),
                many(600, "</g>")
            ),
            format!(
                "<path id='v' d='M0 0{}'/>{}",
                many(3_000, "L9 9"),
                many(100, "<use href='#v'/>")
            ),
            many(20, "<path stroke-dasharray='.001' d='M0 0L800 600'/>"),
            format!(
                "<g stroke-dasharray='.001'>{}</g>",
                many(20, "<path d='M0 0L800 600'/>")
            ),
            format!(
                "<style>path{{stroke-dasharray:.001}}</style>{}",
                many(20, "<path d='M0 0L800 600'/>")
            ),
            many(20, "<path pathLength='1e6' stroke-dasharray='1' d='M0 0L800 600'/>"),
        ] {
            assert!(cost(&hostile).is_err(), "{}", &hostile[..hostile.len().min(200)]);
        }
    }

    #[test]
    fn nothing_hides_from_the_count() {
        for wrong in [
            "<g id='a'><use href='#a'/></g>",
            "<pattern id='a'><path fill='url(#a)' d='M0 0h9'/></pattern><path fill='url(#a)'/>",
            "<style>path{fill:url(#p)}</style><pattern id='p'/>",
            "<style>path{f\\69lter:blur(9px)}</style>",
            "<style>path{filter:blur(9px)}</style>",
            "<style>@import 'a.css'</style>",
            "<path style='--p:url(#p)'/>",
            "<path style='fill:u\\72l(#p)'/>",
            "<use href='#%61'/>",
            "<use href='data:image/svg+xml,a#a'/>",
            "<image href='data:image/svg+xml;base64,PHN2Zy8+'/>",
            "<foreignObject/>",
            "<style xmlns='http://www.w3.org/1999/xhtml'/>",
            "<use href='#a'><set attributeName='href' to='#b'/></use>",
            "<path><set attributeName='fill' to='url(#p)'/></path>",
            "<set href='#a' attributeName='x' to='1'/>",
            "<g mask='inherit'/>",
            "<?xml-stylesheet href='data:text/css,a'?>",
        ] {
            assert!(cost(wrong).is_err(), "{wrong}");
        }
    }

    #[test]
    fn ordinary_drawings_are_easy() {
        let cards = (0..12).fold(String::new(), |mut all, at| {
            let _ = write!(
                all,
                "<g transform='translate({at} 0)'><rect class='card' width='90' height='60' rx='8'/>\
                 <text x='9' y='20'>Step {at}</text><path stroke-dasharray='4 4' marker-end='url(#arrow)' \
                 d='M90 30h30'/></g>"
            );
            all
        });
        let drawing = format!(
            "<title>Steps</title><style>:root{{--ink:#123456}} .card{{fill:url(#warm);stroke:var(--ink)}} \
             text{{font:600 14px sans-serif;opacity:.9}}</style><defs><linearGradient id='warm'>\
             <stop offset='0' stop-color='#fff'/><stop offset='1'/></linearGradient><marker id='arrow'>\
             <path d='M0 0L9 4L0 9z'/></marker><filter id='soft'><feDropShadow dx='0' dy='2'/></filter></defs>\
             <g filter='url(#soft)'>{cards}</g><circle r='4'><animate attributeName='r' values='4;8;4' \
             dur='2s'/></circle><a href='https://example.com'><text>More</text></a>"
        );

        assert!(cost(&drawing).expect("fine") <= EASY);
    }

    #[test]
    fn counting_is_quick_whatever_it_stands_for() {
        let links = (0..4_000).fold(String::new(), |mut all, at| {
            let _ = write!(all, "<g id='a{at}'><use href='#a{}'/></g>", at + 1);
            all
        });
        let deep = "<g>".repeat(25_000) + &"</g>".repeat(25_000);
        let attributes = (0..20_000).fold(String::new(), |all, at| all + &format!(" a{at}=''"));
        let quotes = "font-family:'a';".repeat(200);
        assert!(parse(&svg(&format!("<style>{quotes}</style>"))).is_ok());
        let begun = Instant::now();

        assert!(parse(&svg(&format!("<g{attributes}/>"))).is_err());
        // An apostrophe in a comment hides nothing...
        assert!(parse(&svg(&format!("<!-- don't --><g{attributes}/>"))).is_err());

        let _ = Drawing::of(&svg(&links));
        let _ = Drawing::of(&svg(&deep));
        let _ = Drawing::of(&svg(&"<path id='a' fill='url(#a)'/>".repeat(6_000)));

        assert!(begun.elapsed() < Duration::from_secs(20));
    }

    #[test]
    fn numbers_are_read_as_browsers_do() {
        assert_eq!(numbers("M1.5.5-1e3 #999999 2"), (5, 1_000.0));
        assert_eq!(dashes("4, 2px"), Ok(Some(6.0)));
        assert_eq!(dashes("none"), Ok(None));
        assert!(dashes("calc(1px)").is_err());
    }
}
