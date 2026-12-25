//! Which drawings a browser may show by itself.
//!
//! A few hundred characters of SVG can stand for millions of shapes, and whoever opens the chat would wait for
//! all of them. Nobody can tell what every SVG costs, so only one that's plain by construction shows by itself
//! (`Plain`). Everything else waits until someone asks for it. Counting what all the others repeat (`count`)
//! only finds the worst of them, which can't be kept at all.

use std::collections::HashMap;

use roxmltree::{Document, Error, Node};
use serde::Serialize;

const SVG: &str = "http://www.w3.org/2000/svg";
const XLINK: &str = "http://www.w3.org/1999/xlink";
const XML: &str = "http://www.w3.org/XML/1998/namespace";

/// Both are in plain shapes. What costs more than `EASY` doesn't show by itself, and what costs more than
/// `MOST` can't be kept.
const EASY: u64 = 1_000;
const MOST: u64 = 10_000;

/// What makes up for another shape: a layer of its own, so many corners, letters or dashes, and a filter.
const LAYER: u64 = 20;
const CORNERS: u64 = 20;
const LETTERS: u64 = 10;
const DASHES: f64 = 10.0;
const FILTER: u64 = 200;

const MAX_ATTRIBUTES: usize = 100;
const MAX_NAMESPACES: usize = 50;
const MAX_RULES: usize = 100;

/// Whether a browser may draw it.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum Drawing {
    /// As soon as someone opens it.
    Easy,
    /// Only when someone asks for it, because it may take a while.
    Slow,
    /// Never. It's from before drawings were counted, or from a changed backup.
    TooMuch,
}

impl Drawing {
    pub fn of(source: &str) -> Self {
        let Ok(document) = parse(source) else {
            return Self::TooMuch;
        };

        match count(&document) {
            Err(_) => Self::TooMuch,
            Ok(_) if Plain::read(&document).is_some_and(|plain| plain.cost() <= EASY) => Self::Easy,
            Ok(_) => Self::Slow,
        }
    }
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

/// What an element of a plain drawing comes to, without what it refers to.
#[derive(Clone, Copy, Default)]
struct Size {
    cost: u64,
    corners: u64,
    /// How long its lines are at most, and how often some go from one end of the drawing to the other. Only
    /// dashes make a long line slow.
    length: f64,
    spans: f64,
}

impl Size {
    #[expect(clippy::cast_precision_loss)]
    fn add(&mut self, other: Self, times: u64) {
        self.cost = self.cost.saturating_add(other.cost.saturating_mul(times));
        self.corners = self.corners.saturating_add(other.corners.saturating_mul(times));
        self.length += other.length * times as f64;
        self.spans += other.spans * times as f64;
    }
}

/// How one element draws another one.
#[derive(Clone, Copy, PartialEq, Eq)]
enum By {
    Use,
    Marker,
    Clip,
    Gradient,
}

struct Link {
    from: usize,
    to: String,
    by: By,
}

/// A drawing that has only what's in the lists here. What it refers to doesn't refer to anything itself,
/// except to gradients, which can't hold anything. So its cost is what's in it, and once more for each time
/// something else draws it.
struct Plain<'a, 'input> {
    /// In the order of the document, so everything in an element comes right after it.
    nodes: Vec<Node<'a, 'input>>,
    sizes: Vec<Size>,
    links: Vec<Link>,
    ids: HashMap<&'a str, usize>,
    /// The shortest round of dashes that each element gives itself and everything in it.
    dashes: Vec<Option<f64>>,
    /// The largest number in it, so what isn't a path isn't much longer than that.
    reach: f64,
}

/// Those that hold others. Nothing that's only for lines may be on one, because what's in it would inherit it.
const GROUPS: [&str; 8] = ["svg", "g", "a", "defs", "symbol", "use", "marker", "clipPath"];
const LINES: [&str; 4] = ["path", "line", "polyline", "polygon"];
const SHAPES: [&str; 3] = ["rect", "circle", "ellipse"];
const WORDS: [&str; 4] = ["text", "tspan", "title", "desc"];
const XHTML: &str = "http://www.w3.org/1999/xhtml";

const GRADIENTS: [&str; 2] = ["linearGradient", "radialGradient"];

/// Attributes that say what something is, or where. A longer line or a larger number costs more.
const MEASURED: [&str; 21] = [
    "d",
    "points",
    "x",
    "y",
    "x1",
    "y1",
    "x2",
    "y2",
    "cx",
    "cy",
    "r",
    "rx",
    "ry",
    "fx",
    "fy",
    "dx",
    "dy",
    "width",
    "height",
    "viewBox",
    "transform",
];
const HARMLESS: [&str; 20] = [
    "id",
    "class",
    "type",
    "role",
    "version",
    "aria-label",
    "aria-labelledby",
    "aria-hidden",
    "offset",
    "gradientUnits",
    "gradientTransform",
    "spreadMethod",
    "refX",
    "refY",
    "markerWidth",
    "markerHeight",
    "markerUnits",
    "clipPathUnits",
    "orient",
    "preserveAspectRatio",
];

/// What can be an attribute, in a `style`, or in a `<style>`.
const PROPERTIES: [&str; 30] = [
    "fill",
    "fill-opacity",
    "fill-rule",
    "clip-rule",
    "stroke",
    "stroke-width",
    "stroke-opacity",
    "stroke-linecap",
    "stroke-linejoin",
    "stroke-miterlimit",
    "stroke-dashoffset",
    "stop-color",
    "stop-opacity",
    "color",
    "opacity",
    "display",
    "visibility",
    "overflow",
    "shape-rendering",
    "text-rendering",
    "text-anchor",
    "dominant-baseline",
    "alignment-baseline",
    "letter-spacing",
    "font",
    "font-family",
    "font-size",
    "font-weight",
    "font-style",
    "text-transform",
];

impl<'a, 'input> Plain<'a, 'input> {
    /// Nothing if there's anything in it that isn't plain.
    fn read(document: &'a Document<'input>) -> Option<Self> {
        if document.descendants().any(|node| node.is_pi()) {
            return None;
        }

        let nodes: Vec<_> = document.descendants().filter(Node::is_element).collect();

        if nodes.len() as u64 > EASY {
            return None;
        }

        let mut plain = Self {
            sizes: vec![Size::default(); nodes.len()],
            dashes: vec![None; nodes.len()],
            nodes,
            links: Vec::new(),
            ids: HashMap::new(),
            // What browsers take if it doesn't say how large it is...
            reach: 300.0,
        };

        for at in 0..plain.nodes.len() {
            plain.element(at)?;
        }

        plain.styles()?;

        Some(plain)
    }

    fn element(&mut self, at: usize) -> Option<()> {
        let node = self.nodes[at];
        let name = node.tag_name().name();
        let is_known = GROUPS.contains(&name)
            || LINES.contains(&name)
            || SHAPES.contains(&name)
            || WORDS.contains(&name)
            || GRADIENTS.contains(&name)
            || matches!(name, "stop" | "style" | "metadata");

        self.sizes[at].cost += 1;

        // What drawing programs note down for themselves. Browsers draw nothing of it...
        if self.is_note(at) {
            let is_empty = node.descendants().all(|inside| {
                !inside.is_element() || !matches!(inside.tag_name().namespace(), None | Some(SVG | XHTML))
            });

            // Something could still refer to it, and that isn't worth following...
            return (is_empty && node.attribute("id").is_none_or(|id| self.ids.insert(id, at).is_none())).then_some(());
        }

        // One in another isn't plain...
        if !is_known || node.tag_name().namespace() != Some(SVG) || (name == "svg") != (at == 0) {
            return None;
        }

        if WORDS.contains(&name) || name == "a" {
            let letters: usize = node
                .children()
                .filter(Node::is_text)
                .filter_map(|text| text.text())
                .map(str::len)
                .sum();
            self.sizes[at].cost += letters as u64 / LETTERS;
        }

        self.sizes[at].spans = match name {
            "line" => 3.0,
            _ if SHAPES.contains(&name) => 7.0,
            // Letters can be of any size...
            "text" => f64::INFINITY,
            _ => 0.0,
        };

        for attribute in node.attributes() {
            let (key, value) = (attribute.name(), attribute.value());

            match (attribute.namespace(), key) {
                (Some(XML), "space" | "lang") => {}
                (None | Some(XLINK), "href") if name == "use" => {
                    self.links.push(Link {
                        from: at,
                        to: value.strip_prefix('#').filter(|id| is_plain_id(id))?.to_owned(),
                        by: By::Use,
                    });
                }
                // A link does nothing in an image...
                (None | Some(XLINK), "href" | "target" | "rel" | "title") if name == "a" => {}
                (Some(other), _) if !matches!(other, XML | XLINK) => {}
                (None, "id") => {
                    // Which one counts isn't worth knowing...
                    if self.ids.insert(value, at).is_some() {
                        return None;
                    }
                }
                (None, "style") => self.declarations(at, value)?,
                (None, _) if MEASURED.contains(&key) => self.measure(at, key, value)?,
                (None, _) if HARMLESS.contains(&key) || key.starts_with("data-") => {}
                (None, _) => self.property(at, key, value)?,
                _ => return None,
            }
        }

        Some(())
    }

    /// Whether it's from another program's own language.
    fn is_note(&self, at: usize) -> bool {
        !matches!(self.nodes[at].tag_name().namespace(), None | Some(SVG | XHTML))
    }

    #[expect(clippy::cast_precision_loss)]
    fn measure(&mut self, at: usize, key: &str, value: &str) -> Option<()> {
        let (count, largest) = numbers(value);
        let is_length = !matches!(key, "d" | "points" | "transform" | "viewBox");

        // How long an em is depends on too much, and only words need it...
        if is_length && !WORDS.contains(&self.nodes[at].tag_name().name()) {
            let is_share = value.trim_end().ends_with('%');
            let number = pixels(value.trim().trim_end_matches('%'))?.abs();

            if is_share && number > 100.0 {
                return None;
            }

            self.reach = self.reach.max(number);
        }

        self.reach = self.reach.max(largest);

        // Nothing times that isn't a number any more, and would count as none...
        if self.reach.is_infinite() {
            return None;
        }

        if matches!(key, "d" | "points") {
            // From -9 to 9 and across is less than three times 9, and each line takes at least one number...
            self.sizes[at].length += count as f64 * largest * 3.0;
            self.sizes[at].corners += count;
            self.sizes[at].cost += count / CORNERS;
        }

        Some(())
    }

    fn declarations(&mut self, at: usize, style: &str) -> Option<()> {
        for declaration in style.split(';').map(str::trim).filter(|part| !part.is_empty()) {
            let (name, value) = declaration.split_once(':')?;
            self.property(at, name.trim(), value)?;
        }

        Some(())
    }

    fn property(&mut self, at: usize, name: &str, value: &str) -> Option<()> {
        let element = self.nodes[at].tag_name().name();
        let value = value.trim().trim_end_matches("!important").trim_end();
        let link = value
            .strip_prefix("url(")
            .and_then(|rest| rest.strip_suffix(')'))
            .map(|id| id.trim_matches(['"', '\'']));

        if let Some(id) = link {
            let by = match name {
                "fill" | "stroke" => By::Gradient,
                "marker-start" | "marker-mid" | "marker-end" if LINES.contains(&element) => By::Marker,
                "clip-path" => By::Clip,
                _ => return None,
            };

            self.links.push(Link {
                from: at,
                to: id.strip_prefix('#').filter(|id| is_plain_id(id))?.to_owned(),
                by,
            });

            return Some(());
        }

        if matches!(name, "clip-path" | "marker-start" | "marker-mid" | "marker-end") {
            return (value == "none").then_some(());
        }

        if name == "stroke-dasharray" {
            if let Some(length) = dashes(value)? {
                self.dashes[at] = Some(self.dashes[at].map_or(length, |shortest| shortest.min(length)));
            }

            return Some(());
        }

        if !PROPERTIES.contains(&name) || !is_plain_value(value) {
            return None;
        }

        // A shape is just painted lighter, but a group is drawn apart first...
        if name == "opacity" && GROUPS.contains(&element) {
            self.sizes[at].cost += LAYER;
        }

        Some(())
    }

    /// What a `<style>` says goes for each element it names, as if it were written there.
    fn styles(&mut self) -> Option<()> {
        let mut rules = 0;

        for at in 0..self.nodes.len() {
            if self.nodes[at].tag_name().name() != "style" || self.is_note(at) {
                continue;
            }

            let mut parts = self.nodes[at].children();
            let css = parts.next().and_then(|text| text.text()).unwrap_or_default();

            if parts.next().is_some() || css.contains(['\\', '@']) {
                return None;
            }

            let css = without_comments(css)?;

            for rule in css.split('}').filter(|rule| !rule.trim().is_empty()) {
                let (selectors, declarations) = rule.split_once('{')?;

                if declarations.contains('{') {
                    return None;
                }

                for selector in selectors.split(',').map(str::trim) {
                    rules += 1;

                    if rules > MAX_RULES {
                        return None;
                    }

                    let matching = self.matching(selector)?;

                    for element in matching {
                        self.declarations(element, declarations)?;
                    }
                }
            }
        }

        Some(())
    }

    /// The elements that a plain selector names: `rect`, `.box` or `#total`.
    fn matching(&self, selector: &str) -> Option<Vec<usize>> {
        let (kind, name) = match selector.chars().next()? {
            kind @ ('.' | '#') => (Some(kind), &selector[1..]),
            _ => (None, selector),
        };

        if name.contains(['.', ':']) || !is_plain_id(name) {
            return None;
        }

        let is_meant = |node: &Node| match kind {
            Some('.') => node
                .attribute("class")
                .is_some_and(|all| all.split_whitespace().any(|one| one == name)),
            Some(_) => node.attribute("id") == Some(name),
            None => node.tag_name().name() == name,
        };

        Some((0..self.nodes.len()).filter(|at| is_meant(&self.nodes[*at])).collect())
    }

    /// Everything in an element, itself included.
    fn within(&self, at: usize) -> std::ops::Range<usize> {
        at..at + self.nodes[at].descendants().filter(Node::is_element).count()
    }

    /// In plain shapes, or more than there can be if something refers further than one step.
    fn cost(&self) -> u64 {
        let mut total = Size::default();

        for size in &self.sizes {
            total.add(*size, 1);
        }

        // What each one comes to that something refers to...
        let mut targets: HashMap<usize, Size> = HashMap::new();
        // ...all that's drawn by reference, and what of it can have dashes.
        let mut again = Size::default();
        // Not from the line that a marker is on, or from what's clipped...
        let mut dashed = Size::default();

        for Link { from, to, by } in &self.links {
            // Nothing is drawn for what isn't there...
            let Some(&target) = self.ids.get(to.as_str()) else {
                continue;
            };
            let name = self.nodes[target].tag_name().name();
            let fits = match by {
                By::Gradient => GRADIENTS.contains(&name),
                By::Marker => name == "marker",
                By::Clip => name == "clipPath",
                By::Use => matches!(name, "g" | "symbol" | "text") || LINES.contains(&name) || SHAPES.contains(&name),
            };

            if !fits {
                return u64::MAX;
            }

            let size = match targets.get(&target) {
                Some(size) => *size,
                None => {
                    let Some(size) = self.size_of(target) else {
                        return u64::MAX;
                    };
                    targets.insert(target, size);
                    size
                }
            };

            let times = match by {
                By::Gradient => {
                    total.cost = total.cost.saturating_add(size.cost / LAYER);
                    continue;
                }
                By::Marker => self.sizes[*from].corners + 2,
                By::Clip => {
                    total.cost = total.cost.saturating_add(LAYER);
                    1
                }
                By::Use => 1,
            };

            again.add(size, times);

            if *by == By::Use || self.has_dashes(target) {
                dashed.add(size, times);
            }
        }

        total.add(again, 1);
        total.cost.saturating_add(self.dashed(dashed))
    }

    /// Whether there are dashes on an element, on anything in it, or on anything around it.
    fn has_dashes(&self, at: usize) -> bool {
        self.dashes.iter().enumerate().any(|(other, length)| {
            length.is_some() && (self.within(at).contains(&other) || self.within(other).contains(&at))
        })
    }

    /// What's drawn once more with each reference, if nothing in there refers any further.
    fn size_of(&self, target: usize) -> Option<Size> {
        let within = self.within(target);
        let mut size = Size::default();

        if self
            .links
            .iter()
            .any(|link| link.by != By::Gradient && within.contains(&link.from))
        {
            return None;
        }

        for part in &self.sizes[within] {
            size.add(*part, 1);
        }

        Some(size)
    }

    /// What the dashes come to.
    #[expect(clippy::cast_possible_truncation, clippy::cast_sign_loss)]
    fn dashed(&self, again: Size) -> u64 {
        let rounds = |size: Size, length: f64| (size.length + size.spans * self.reach) / length;
        let own = self.dashes.iter().enumerate().filter_map(|(at, length)| {
            let length = (*length)?;
            let mut size = Size::default();
            self.sizes[self.within(at)].iter().for_each(|part| size.add(*part, 1));

            Some(rounds(size, length))
        });
        let shortest = self.dashes.iter().flatten().copied().reduce(f64::min);
        let others = shortest.map_or(0.0, |length| rounds(again, length));

        // Too large a number becomes the largest there is...
        ((own.sum::<f64>() + others) / DASHES) as u64
    }
}

fn is_plain_id(id: &str) -> bool {
    !id.is_empty() && id.chars().all(|char| char.is_alphanumeric() || "_-.:".contains(char))
}

/// A stylesheet as browsers read it. Nothing if a comment or a text in it could make the two differ about
/// where a rule ends.
fn without_comments(css: &str) -> Option<String> {
    let mut plain = String::with_capacity(css.len());
    let mut quote = None;
    let mut rest = css;

    while let Some(char) = rest.chars().next() {
        if quote.is_none() && rest.starts_with("/*") {
            // It parts two words, as a space does...
            plain.push(' ');
            rest = &rest[rest.find("*/").filter(|end| *end > 1)? + 2..];
            continue;
        }

        match quote {
            Some(open) if open == char => quote = None,
            Some(_) if "{};:/\n\r\u{c}".contains(char) => return None,
            None if matches!(char, '"' | '\'') => quote = Some(char),
            _ => {}
        }

        plain.push(char);
        rest = &rest[char.len_utf8()..];
    }

    quote.is_none().then_some(plain)
}

/// How long something is on the screen, if that depends on nothing else.
fn pixels(length: &str) -> Option<f64> {
    const UNITS: [(&str, f64); 6] = [
        ("px", 1.0),
        ("pt", 4.0 / 3.0),
        ("pc", 16.0),
        ("mm", 96.0 / 25.4),
        ("cm", 96.0 / 2.54),
        ("in", 96.0),
    ];

    let (number, unit) = UNITS
        .iter()
        .find_map(|(unit, size)| Some((length.strip_suffix(unit)?, *size)))
        .unwrap_or((length, 1.0));

    Some(number.parse::<f64>().ok()? * unit)
}

/// Whether it's only words, numbers and colours. Nothing that's kept elsewhere, and nothing from above.
fn is_plain_value(value: &str) -> bool {
    let functions = value.split('(').rev().skip(1);
    let are_colours = functions
        .map(|before| before.rsplit([' ', ',', ')']).next().unwrap_or_default().trim())
        .all(|name| matches!(name, "rgb" | "rgba" | "hsl" | "hsla"));

    are_colours && !value.contains(['\\', '{', '@']) && !value.contains("/*") && !value.contains("inherit")
}

/// How many numbers and commands there are, which is at least as many as there are corners, and the largest
/// number.
fn numbers(text: &str) -> (u64, f64) {
    let mut count = 0;
    let mut largest: f64 = 0.0;
    let mut rest = text;

    while let Some(first) = rest.chars().next() {
        let length = if first.is_ascii_digit() || first == '.' {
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

/// How long one round of dashes is. Nothing inside if the line isn't dashed, and nothing at all if it's not
/// plain numbers.
#[expect(clippy::option_option, reason = "a plain line is something else than an unknown one")]
fn dashes(value: &str) -> Option<Option<f64>> {
    if value == "none" {
        return Some(None);
    }

    let lengths: Option<Vec<f64>> = value
        .split(|char: char| char == ',' || char.is_ascii_whitespace())
        .filter(|part| !part.is_empty())
        .map(|part| part.trim_end_matches("px").parse().ok())
        .collect();
    let length: f64 = lengths?.iter().sum();

    // Dashes of no length at all are a plain line...
    Some((length > 0.0).then_some(length))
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
/// can't be kept. It looks at each element once, whatever they stand for, and misses some that are slow.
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
                        By::Marker | By::Gradient => sum.shapes,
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

    const FULL: &str = "<rect width='800' height='600'/>";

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
    fn what_nanos_usually_draw_shows_by_itself() {
        let chart = format!(
            "<title>Sales</title><style>.bar{{fill:#c2562b}} .axis, line{{stroke:#999;stroke-width:1}}
             text{{font:600 12px 'Inter', sans-serif; fill:rgba(0, 0, 0, .7)}}</style>
             <g stroke='#ddd' stroke-dasharray='4 4'>{}</g>{}",
            many(6, |at| format!("<line x1='40' x2='760' y1='{0}' y2='{0}'/>", at * 90)),
            many(24, |at| format!(
                "<rect class='bar' x='{}' y='99' width='20' height='{at}' rx='3'/>
                 <text x='{}' dy='.35em' text-anchor='middle'>{at}</text>",
                at * 30,
                at * 30
            ))
        );
        let flowchart = format!(
            "<defs><marker id='arrow' viewBox='0 0 10 10' refX='9' refY='5' markerWidth='6' markerHeight='6'
             orient='auto-start-reverse'><path d='M 0 0 L 10 5 L 0 10 z' fill='context-stroke'/></marker></defs>{}",
            many(14, |at| format!(
                "<g transform='translate({at} 9)'><rect width='120' height='44' rx='8' fill='#fff' stroke='#333'/>
                 <text x='60' y='26' style='font-size:13px; font-weight:bold'>Step {at}</text></g>
                 <path d='M 60 44 C 60 60, 80 70, 80 90' fill='none' stroke='#333' marker-end='url(#arrow)'/>"
            ))
        );
        let logo = "<defs><linearGradient id='warm' x1='0' y1='0' x2='1' y2='1' gradientUnits='objectBoundingBox'>
                    <stop offset='0%' stop-color='#ffb347'/><stop offset='100%' style='stop-color:#c2562b'/>
                    </linearGradient><clipPath id='round'><circle cx='50' cy='50' r='50'/></clipPath>
                    <symbol id='leaf' viewBox='0 0 9 9'><path d='M0 0q9 0 9 9' fill='url(#warm)'/></symbol></defs>
                    <g clip-path='url(#round)' opacity='.9'><rect width='100%' height='100%' fill='url(#warm)'/>
                    <use href='#leaf' x='9' width='20' height='20'/><use href='#leaf' x='40' width='20'/></g>";
        let icon = "<g fill='none' stroke='currentColor' stroke-width='2' stroke-linecap='round'>
                    <path d='M12 2v20M17 5H9.5a3.5 3.5 0 0 0 0 7h5a3.5 3.5 0 0 1 0 7H6'/><circle cx='12' cy='12' r='10'/></g>";

        let dashed = flowchart.replace("marker-end", "stroke-dasharray='6 4' marker-end");
        let commented = "<style>/* Boxes: 'a' */ .a{fill:red} /**/ .b /* } */ {stroke:blue}</style>
                         <rect class='a' width='20mm' height='12pt'/><a href='https://example.com'><text y='9'>More</text></a>";
        let noted = "<metadata><n:RDF xmlns:n='urn:notes'><n:about n:id='a'>Me</n:about></n:RDF></metadata>
                     <g xmlns:n='urn:notes' n:label='Layer 1'><n:view id='base'/><path d='M0 0h9'/></g>";

        for typical in [&chart, &flowchart, &dashed, logo, icon, commented, noted] {
            assert_eq!(Drawing::of(&svg(typical)), Drawing::Easy, "{typical}");
        }
    }

    #[test]
    fn whatever_draws_the_same_again_and_again_does_not() {
        let pattern = |id: usize, inside: &str| {
            format!("<pattern id='p{id}' width='790' height='590' patternUnits='userSpaceOnUse'>{inside}</pattern>")
        };
        let marker = |id: usize, inside: &str| format!("<marker id='m{id}'>{inside}</marker>");
        let line = "<path d='M0 0h9h9h9h9h9v4'/>";

        for hostile in [
            doubled(8),
            doubled(26),
            doubled(1_000),
            pattern(0, line)
                + &many(9, |at| {
                    let shapes = FULL.repeat(12);
                    let fills = format!("<use fill='url(#p{at})' href='#g{at}'/>");
                    format!("<g id='g{at}'>{shapes}</g>{}", pattern(at + 1, &fills))
                })
                + "<rect width='800' height='600' fill='url(#p9)'/>",
            pattern(0, line)
                + &many(17, |at| {
                    format!("<g fill='url(#p{at})'>{}</g>", pattern(at + 1, &FULL.repeat(2)))
                })
                + "<rect width='800' height='600' fill='url(#p17)'/>",
            marker(0, line)
                + &many(12, |at| {
                    format!("<g marker-mid='url(#m{at})'>{}</g>", marker(at + 1, line))
                })
                + "<path marker-mid='url(#m12)' d='M0 0h9h9v4'/>",
            marker(0, line)
                + &many(12, |at| {
                    let uses = format!("<use marker-mid='url(#m{at})' href='#q{at}'/>");
                    format!("<path id='q{at}' d='M0 0h9h9v4'/>{}", marker(at + 1, &uses))
                })
                + "<path marker-mid='url(#m12)' d='M0 0h9h9v4'/>",
            marker(0, &line.repeat(9)) + &format!("<path marker-mid='url(#m0)' d='M0 0{}'/>", "h9".repeat(400)),
            format!("<text id='t'><a>{}</a></text>", "words ".repeat(9_000))
                + &many(300, |at| format!("<use href='#t' y='{at}'/>")),
            format!("<text id='t'>{}</text>", "words ".repeat(900))
                + &many(300, |at| format!("<use href='#t' y='{at}'/>")),
            format!("<path id='v' d='M0 0{}'/>", "L9 9".repeat(3_000)) + &"<use href='#v'/>".repeat(100),
            FULL.repeat(1_100),
            format!("{}{FULL}{}", "<g opacity='.9'>".repeat(300), "</g>".repeat(300)),
            format!(
                "<style>g{{opacity:.9}}</style>{}{FULL}{}",
                "<g>".repeat(300),
                "</g>".repeat(300)
            ),
            format!("<clipPath id='c'>{line}</clipPath>") + &format!("<g clip-path='url(#c)'>{FULL}</g>").repeat(99),
        ] {
            assert!(parse(&svg(&hostile)).is_ok(), "{hostile}");
            assert_ne!(
                Drawing::of(&svg(&hostile)),
                Drawing::Easy,
                "{}",
                &hostile[..hostile.len().min(300)]
            );
        }
    }

    #[test]
    fn only_what_is_on_the_lists_shows_by_itself() {
        let style = |css: &str| format!("<style>{css}</style><g><path d='M0 0h9'/><text>a</text></g>");
        let shadows = "1px 3px 60px red,".repeat(1_000);

        for unknown in [
            style(&format!("text{{text-shadow:{shadows} 0 0 red}}")),
            style("svg{background:radial-gradient(circle,#f01,#000)}"),
            style("svg{box-shadow:inset 0 0 200px #f00}"),
            style("g:not(z g a){fill:red}"),
            style("g:has(path){fill:red}"),
            style("g path{fill:red}"),
            style("path:not(z~path+a){fill:red}"),
            style("*{fill:red}"),
            style("path{filter:blur(9px)}"),
            style("path{f\\69lter:blur(9px)}"),
            style("path{fill:var(--a)}"),
            style("path{--a:red}"),
            style("svg{animation:a 1s infinite}@keyframes a{to{fill:red}}"),
            style("@import 'a.css';"),
            style("/*'*/path{filter:blur(9px)}/*'*/"),
            style("text{font-family:'/*'} path{filter:blur(9px)} g{font-family:'*/'}"),
            style("path{font-family:'} nobody{fill:'; filter:blur(9px)}"),
            style("path{fill:red} /* open"),
            style("path{fi/**/lter:blur(9px)}"),
            style("/*/path{filter:blur(9px)}/*/"),
            "<n:a xmlns:n='urn:notes'><style>path{filter:blur(9px)}</style></n:a>".to_owned(),
            "<n:a xmlns:n='urn:notes' id='a'/><use href='#a'/>".to_owned(),
            "<path d='M0 0L1e999 9' stroke='red' stroke-dasharray='1'/>".to_owned(),
            "<text font-size='90000' stroke='red' stroke-dasharray='2'>S</text>".to_owned(),
            "<text id='a' font-size='90000'>S</text><use href='#a' stroke-dasharray='2'/>".to_owned(),
            "<circle r='900in' stroke='red' stroke-dasharray='9'/>".to_owned(),
            format!(
                "<g stroke-dasharray='.01'><marker id='m'><path d='M0 0h9'/></marker></g>
                 <path marker-mid='url(#m)' d='M0 0{}'/>",
                "h9".repeat(99)
            ),
            style(&"path{fill:red}".repeat(MAX_RULES + 1)),
            format!("{FULL}<g style='mix-blend-mode:difference'>{FULL}</g>"),
            "<g style='fill:red;filter:blur(9px)'/>".to_owned(),
            "<g filter='url(#f)'/>".to_owned(),
            "<g mask='url(#f)'/>".to_owned(),
            "<g clip-path='inherit'/>".to_owned(),
            "<g fill='url(#f) red'/>".to_owned(),
            "<g fill='URL(#f)'/>".to_owned(),
            "<g marker-end='url(#f)'/>".to_owned(),
            "<g onload='alert(1)'/>".to_owned(),
            "<filter id='f'><feTurbulence numOctaves='9999'/></filter>".to_owned(),
            "<pattern id='p'/><rect width='9' height='9' fill='url(#p)'/>".to_owned(),
            "<rect width='9' height='9'><animate attributeName='x' values='0;9' dur='1s'/></rect>".to_owned(),
            "<image href='data:image/png;base64,AA=='/>".to_owned(),
            "<foreignObject/>".to_owned(),
            "<script>for(;;){}</script>".to_owned(),
            format!("<svg>{FULL}</svg>"),
            "<use href='https://example.com/a.svg#b'/>".to_owned(),
            "<use href='#%61'/>".to_owned(),
            "<linearGradient id='a' href='#b'/><linearGradient id='b'/>".to_owned(),
            "<g id='a'/><g id='a'/>".to_owned(),
            "<circle r='900em' stroke='red' stroke-dasharray='9'/>".to_owned(),
            "<circle r='90' stroke='red' stroke-dasharray='.1em'/>".to_owned(),
            "<circle r='90' pathLength='1e9' stroke='red' stroke-dasharray='1'/>".to_owned(),
            "<circle r='9e9' stroke='red' stroke-dasharray='1'/>".to_owned(),
            "<path d='M0 0L800 600' stroke='red' stroke-dasharray='.0001'/>".to_owned(),
            "<circle r='300' stroke='red' stroke-width='600' stroke-dasharray='.02'/>".to_owned(),
            "<path id='a' d='M0 0L800 600'/><g stroke-dasharray='.01'><use href='#a'/></g>".to_owned(),
            "<g stroke-dasharray='.0001'><path d='M0 0L800 600' stroke='red'/></g>".to_owned(),
            "<text xmlns='http://www.w3.org/1999/xhtml'>a</text>".to_owned(),
            "<?xml-stylesheet href='data:text/css,a'?>".to_owned(),
        ] {
            assert!(parse(&svg(&unknown)).is_ok(), "{unknown}");
            assert_ne!(
                Drawing::of(&svg(&unknown)),
                Drawing::Easy,
                "{}",
                &unknown[..unknown.len().min(300)]
            );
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
        assert_eq!(Drawing::of(&svg(&doubled(26))), Drawing::TooMuch);
        assert_eq!(Drawing::of(&svg(&doubled(8))), Drawing::Slow);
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
            let _ = Drawing::of(&svg(&long));
        }

        assert!(begun.elapsed() < Duration::from_secs(20));
    }

    #[test]
    fn numbers_are_read_as_browsers_do() {
        assert_eq!(numbers("M1.5.5-1e3 2"), (5, 1_000.0));
        assert_eq!(dashes("4, 2px"), Some(Some(6.0)));
        assert_eq!(dashes("none"), Some(None));
        assert_eq!(dashes("calc(1px)"), None);
    }
}
