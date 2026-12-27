//! Using a page by what it looks like: a point on a picture of it, or whatever has the keyboard.

use std::io::Cursor;

use image::{GrayImage, ImageFormat, ImageReader};
use serde::{Deserialize, Serialize};
use serde_json::{Value, json};

use super::browser::{
    JPEG, MAX_LINE_CHARS, READS, SETTLE, SETTLED_PATIENCE, failure, moved, parse_address, refuse_cards, restless,
    shorten, stay_on,
};
use super::docker::unavailable;
use super::{Mode, Sandbox};

/// Which part of which page is in sight. It's one text, for the reason `OPEN_NOW` is.
pub(super) const IN_SIGHT: &str = "[location.href, performance.timeOrigin, innerWidth, innerHeight, \
    Math.round(scrollX), Math.round(scrollY)].join('\\n')";
const CHANGED: &str = "nanocrew: changed";
const IN_FRAME: &str = "nanocrew: frame";
const TAKES_FILES: &str = "nanocrew: files";
const TAKES_PASSWORD: &str = "nanocrew: password";
/// How far around a point two pictures are compared.
const AROUND: u32 = 40;
/// How much lighter or darker a dot may be, and how many may be more than that. Pictures lose a little,
/// and a button may light up.
const LIKE: u8 = 32;
const UNLIKE_IN_A_HUNDRED: usize = 12;

/// A picture of the page, with what it takes to use a point on it.
#[derive(Clone, Debug)]
pub struct Sight {
    pub address: String,
    /// A JPEG.
    pub image: Vec<u8>,
    pub view: View,
    /// What a pop-up asked. It's always turned down.
    pub dismissed: Option<String>,
    /// The windows on a desktop, from the top one down, if it said which.
    pub windows: Option<Vec<Window>>,
}

/// A window on the desktop, as its program describes it.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Window {
    pub title: String,
    /// Where its top left corner is on the picture. It can be beyond the edge.
    pub x: i32,
    pub y: i32,
    pub width: u32,
    pub height: u32,
    /// Whether it gets what's typed.
    pub has_keyboard: bool,
    pub minimized: bool,
}

/// What a picture shows, to tell whether a point on it is still the same place.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct View {
    /// The page's address, when it began, its size and how far it's scrolled, one a line.
    in_sight: String,
    pub width: u32,
    pub height: u32,
}

/// A point on a picture of a page.
pub struct Spot<'a> {
    /// The start of the page's address, or all of it.
    pub site: &'a str,
    pub view: &'a View,
    pub at: (u32, u32),
    /// The picture, when its owner said yes to this point on it. What's there has to look the same then.
    pub looked_like: Option<&'a [u8]>,
}

/// A point on a page, in whole pixels of its own.
type Place = (f64, f64);

#[derive(Clone, Copy, Debug)]
pub enum Gesture {
    Click,
    DragTo((u32, u32)),
}

/// What to press, for whatever has the keyboard.
#[derive(Clone, Copy, Debug)]
pub enum Keys<'a> {
    Text(&'a str),
    Key(&'a str),
}

impl View {
    /// All of a desktop, which never scrolls and is no page.
    pub(super) fn of_desktop(width: u32, height: u32) -> Self {
        Self {
            in_sight: super::DESKTOP.to_owned(),
            width,
            height,
        }
    }

    pub(super) const fn holds(&self, (x, y): (u32, u32)) -> bool {
        x < self.width && y < self.height
    }

    /// Where a point of the picture is on the page. Its owner may have zoomed in, so they can differ.
    fn on_page(&self, (x, y): (u32, u32)) -> laravel::Result<Place> {
        let mut sizes = self.in_sight.lines().skip(2).map(|size| size.parse::<f64>().ok());
        let (Some(Some(width)), Some(Some(height))) = (sizes.next(), sizes.next()) else {
            return Err(changed());
        };

        if !self.holds((x, y)) {
            return Err(laravel::abort_with(
                422,
                format!(
                    "That point isn't on the picture, which is {} wide and {} high.",
                    self.width, self.height
                ),
            ));
        }

        // agent-browser only takes whole ones...
        let to = |at: u32, size: f64, of: u32| ((f64::from(at) + 0.5) * size / f64::from(of)).floor();

        Ok((to(x, width, self.width), to(y, height, self.height)))
    }
}

impl Sandbox {
    /// Look at the page that's open.
    pub async fn see(&self, name: &str) -> laravel::Result<Sight> {
        if let Mode::Fake(fake) = &*self.here()? {
            return Ok(fake.sight());
        }

        let settle = SETTLE.replace("$PATIENCE", &SETTLED_PATIENCE.as_millis().to_string());
        let looks = self.looks_for_cards(name);
        let mut look = vec![
            // A question in a pop-up blocks the page until it's answered...
            json!(["dialog", "status"]),
            json!(["dialog", "dismiss"]),
            json!(["eval", settle]),
            json!(["eval", IN_SIGHT]),
            json!(["screenshot", "/home/browser/page.jpg"]),
            json!(["eval", IN_SIGHT]),
        ];
        look.splice(4..4, looks.clone());
        look.extend(looks);
        let mut dismissed = None;

        for _ in 0..READS {
            let mut answers = self.browse(name, &look, &[]).await?;
            refuse_cards(&mut answers, 4)?;
            let [dialog, _, _, before, picture, after] = answers.as_slice() else {
                return Err(unavailable("the browser gave half an answer"));
            };
            let message = shorten(&dialog.text("message"), MAX_LINE_CHARS);
            dismissed = dismissed.or(Some(message).filter(|message| !message.is_empty()));

            let Some(in_sight) = before.value().and_then(Value::as_str) else {
                return Err(failure(before));
            };
            let address = in_sight.lines().next().unwrap_or_default();

            if address.is_empty() || address == "about:blank" {
                return Err(laravel::abort_with(422, "No page is open. Open one first."));
            }

            if picture.success && before.value() == after.value() {
                let image = self.picture(name).await?;
                let (width, height) = ImageReader::with_format(Cursor::new(&image), ImageFormat::Jpeg)
                    .into_dimensions()
                    .map_err(|_| laravel::abort_with(422, "The browser couldn't take a picture."))?;

                return Ok(Sight {
                    address: shorten(address, MAX_LINE_CHARS),
                    image,
                    view: View {
                        in_sight: in_sight.to_owned(),
                        width,
                        height,
                    },
                    dismissed,
                    windows: None,
                });
            }
        }

        Err(restless())
    }

    /// Click at a point of a picture, or drag from there, and see what it became.
    ///
    /// It has to be the same page as in the picture, scrolled just as far, and on the site that this was
    /// approved for. All of that is looked at again right before, when the pointer is there already, because
    /// that can bring something else up.
    pub async fn use_spot(&self, name: &str, spot: &Spot<'_>, gesture: Gesture) -> laravel::Result<Sight> {
        let origin = parse_address(spot.site)?.origin().ascii_serialization();
        let mut points = vec![spot.view.on_page(spot.at)?];

        if let Gesture::DragTo(to) = gesture {
            points.push(spot.view.on_page(to)?);
        }

        if let Mode::Fake(fake) = &*self.here()? {
            return if fake.page().address.starts_with(&origin) {
                Ok(fake.sight())
            } else {
                Err(moved(&origin))
            };
        }

        self.refuse_frames(name, &points).await?;

        if let Some(then) = spot.looked_like {
            let now = self.see(name).await?;

            if now.view != *spot.view || !looks_alike(then, &now.image, Some(spot.at)) {
                return Err(changed());
            }
        }

        let guard = json!(["eval", stay_on(&origin)]);
        let is_same = json!(["eval", same_view(&spot.view.in_sight)]);
        let mouse = |(x, y): Place| json!(["mouse", "move", x.to_string(), y.to_string()]);
        let mut steps = vec![guard.clone(), is_same.clone(), mouse(points[0])];
        steps.extend(points.iter().map(|point| json!(["eval", free(*point)])));
        steps.extend([guard, is_same, json!(["mouse", "down"])]);

        if let [(from_x, from_y), (to_x, to_y)] = points[..] {
            // Many pages only take it for a drag once the pointer moved a little on its way...
            let on_the_way = |part: f64| {
                let between = |from: f64, to: f64| (from + (to - from) * part).round();

                (between(from_x, to_x), between(from_y, to_y))
            };
            steps.extend([0.1, 0.5, 0.9, 1.0].map(|part| mouse(on_the_way(part))));
        }

        steps.push(json!(["mouse", "up"]));
        self.act(name, &steps).await.map_err(|error| told(error, &origin))?;

        self.see(name).await
    }

    /// Scroll whatever is at a point of a picture, and see what it became.
    pub async fn scroll(&self, name: &str, view: &View, at: (u32, u32), by: (i32, i32)) -> laravel::Result<Sight> {
        let (x, y) = view.on_page(at)?;

        if let Mode::Docker(_) = &*self.here()? {
            let steps = [
                json!(["mouse", "move", x.to_string(), y.to_string()]),
                json!(["eval", scrolled((x, y), by)]),
            ];
            self.act(name, &steps).await?;
        }

        self.see(name).await
    }

    /// Type for whatever has the keyboard, and see what it became. Never in a password field, which is only
    /// for the owner.
    pub async fn press(&self, name: &str, site: &str, keys: &[Keys<'_>]) -> laravel::Result<Sight> {
        let origin = parse_address(site)?.origin().ascii_serialization();

        if let Mode::Fake(fake) = &*self.here()? {
            return if fake.page().address.starts_with(&origin) {
                Ok(fake.sight())
            } else {
                Err(moved(&origin))
            };
        }

        for keys in keys {
            let keys = match keys {
                Keys::Text(text) => json!(["keyboard", "type", text]),
                Keys::Key(key) => json!(["press", key]),
            };
            let steps = [json!(["eval", stay_on(&origin)]), json!(["eval", HAS_KEYBOARD]), keys];
            self.act(name, &steps).await.map_err(|error| told(error, &origin))?;
        }

        self.see(name).await
    }

    /// A page can lie about what's at a point, but not about the frames that the browser itself lists. One
    /// can lie unseen over a button and belong to a site where the nano is signed in.
    async fn refuse_frames(&self, name: &str, points: &[Place]) -> laravel::Result<()> {
        let answers = self.browse(name, &[json!(["snapshot", "-i"])], &[]).await?;
        let refs = answers
            .first()
            .and_then(|answer| answer.result.as_ref()?["refs"].as_object());
        let frames: Vec<_> = refs
            .into_iter()
            .flatten()
            .filter(|(_, control)| {
                control["role"]
                    .as_str()
                    .is_some_and(|role| role.eq_ignore_ascii_case("iframe"))
            })
            .map(|(reference, _)| json!(["get", "box", format!("@{reference}")]))
            .collect();

        if frames.is_empty() {
            return Ok(());
        }

        let boxes = self.browse(name, &frames, &[]).await?;
        let holds = |frame: &Value, (x, y): Place| {
            let side = |side: &str| frame[side].as_f64();
            let (Some(left), Some(top), Some(width), Some(height)) =
                (side("x"), side("y"), side("width"), side("height"))
            else {
                return false;
            };

            (left..=left + width).contains(&x) && (top..=top + height).contains(&y)
        };
        let is_in_one = boxes
            .iter()
            .filter_map(|answer| answer.result.as_ref())
            .any(|frame| points.iter().any(|point| holds(frame, *point)));

        if is_in_one { Err(in_a_frame()) } else { Ok(()) }
    }
}

/// Fails unless the same part of the same page is in sight.
fn same_view(in_sight: &str) -> String {
    format!(
        "if ({IN_SIGHT} !== {}) throw new Error({})",
        json!(in_sight),
        json!(CHANGED)
    )
}

/// Fails if a click at a point would go to a frame, or open a window to pick files from.
fn free((x, y): Place) -> String {
    format!(
        "(() => {{
            let at = document.elementFromPoint({x}, {y});
            for (let inner; (inner = at?.shadowRoot?.elementFromPoint({x}, {y})) && inner !== at; ) at = inner;
            if (/^(i?frame|object|embed|fencedframe)$/i.test(at?.tagName ?? '')) throw new Error({frame});
            const field = at?.closest('label')?.control ?? at;
            if (field?.tagName === 'INPUT' && field.type === 'file') throw new Error({files});
        }})()",
        frame = json!(IN_FRAME),
        files = json!(TAKES_FILES),
    )
}

/// Scrolls whatever is at a point, or the first thing around it that can. agent-browser's own wheel always
/// turns in the page's top left corner. Maps and the like do something of their own with one, so they hear of
/// it first.
fn scrolled((x, y): Place, (right, down): (i32, i32)) -> String {
    format!(
        "(() => {{
            let at = document.elementFromPoint({x}, {y});
            for (let inner; (inner = at?.shadowRoot?.elementFromPoint({x}, {y})) && inner !== at; ) at = inner;
            const page = document.scrollingElement;
            const wheel = new WheelEvent('wheel', {{
                deltaX: {right}, deltaY: {down}, clientX: {x}, clientY: {y},
                bubbles: true, cancelable: true, composed: true,
            }});
            if (at && !at.dispatchEvent(wheel)) return;
            for (let box = at; ; box = box.parentElement ?? box.getRootNode().host) {{
                const last = !box || box === page || box === document.body;
                const by = last ? page : box;
                const style = getComputedStyle(by);
                if (last || /auto|scroll/.test(style.overflowX + style.overflowY)) {{
                    const [left, top] = [by.scrollLeft, by.scrollTop];
                    by.scrollBy({{ left: {right}, top: {down}, behavior: 'instant' }});
                    if (last || by.scrollLeft !== left || by.scrollTop !== top) return;
                }}
            }}
        }})()"
    )
}

/// Fails if what has the keyboard is another site's, or takes a password. Editors often listen in a frame of
/// their own, which is fine.
const HAS_KEYBOARD: &str = "(() => {
    let at = document.activeElement;
    for (;;) {
        if (at?.shadowRoot?.activeElement) at = at.shadowRoot.activeElement;
        else if (/^(i?frame|object|embed|fencedframe)$/i.test(at?.tagName ?? '')) {
            if (!at.contentDocument) throw new Error('nanocrew: frame');
            at = at.contentDocument.activeElement;
        } else break;
    }
    if (at?.type === 'password') throw new Error('nanocrew: password');
})()";

fn told(error: laravel::Error, origin: &str) -> laravel::Error {
    let said = error.to_string();

    if said.contains(super::browser::MOVED) {
        moved(origin)
    } else if said.contains(CHANGED) {
        changed()
    } else if said.contains(IN_FRAME) {
        in_a_frame()
    } else if said.contains(TAKES_FILES) {
        laravel::abort_with(
            422,
            "That's for picking a file. Read the page, and use upload_file with its ref.",
        )
    } else if said.contains(TAKES_PASSWORD) {
        laravel::abort_with(
            422,
            "That's a password field, and you may not type there. Use sign_in with a saved login, or request_login to get one.",
        )
    } else {
        error
    }
}

fn changed() -> laravel::Error {
    laravel::abort_with(
        422,
        "The page isn't as it was in that picture, so nothing was done. Look at it again with see_page.",
    )
}

fn in_a_frame() -> laravel::Error {
    laravel::abort_with(
        422,
        "That's in a frame, which can belong to another site, so it can't be used.",
    )
}

/// Whether two pictures show about the same around a point, or everywhere.
pub(super) fn looks_alike(then: &[u8], now: &[u8], around: Option<(u32, u32)>) -> bool {
    let read = |bytes: &[u8]| -> Option<GrayImage> {
        let image = image::load_from_memory_with_format(bytes, ImageFormat::Jpeg).ok()?;

        Some(image.into_luma8())
    };
    let (Some(then), Some(now)) = (read(then), read(now)) else {
        return false;
    };

    if then.dimensions() != now.dimensions() {
        return false;
    }

    let (columns, rows) = match around {
        Some((x, y)) => (
            x.saturating_sub(AROUND)..(x + AROUND).min(then.width()),
            y.saturating_sub(AROUND)..(y + AROUND).min(then.height()),
        ),
        None => (0..then.width(), 0..then.height()),
    };
    let dots: Vec<_> = rows.flat_map(|y| columns.clone().map(move |x| (x, y))).collect();
    let unlike = dots
        .iter()
        .filter(|(x, y)| then.get_pixel(*x, *y)[0].abs_diff(now.get_pixel(*x, *y)[0]) > LIKE)
        .count();

    unlike * 100 <= dots.len() * UNLIKE_IN_A_HUNDRED
}

/// A picture of nothing much, for fakes.
pub(super) fn blank(address: &str) -> Sight {
    let mut image = Cursor::new(Vec::new());
    let written = GrayImage::from_pixel(80, 60, image::Luma([240])).write_to(&mut image, ImageFormat::Jpeg);
    let image = written.map_or_else(|_| JPEG.to_vec(), |()| image.into_inner());

    Sight {
        address: address.to_owned(),
        image,
        view: View {
            in_sight: format!("{address}\n1\n80\n60\n0\n0"),
            width: 80,
            height: 60,
        },
        dismissed: None,
        windows: None,
    }
}

#[cfg(test)]
mod tests {
    use image::Luma;

    use super::*;

    fn picture(shade: impl Fn(u32, u32) -> u8) -> Vec<u8> {
        let mut bytes = Cursor::new(Vec::new());
        GrayImage::from_fn(300, 200, |x, y| Luma([shade(x, y)]))
            .write_to(&mut bytes, ImageFormat::Jpeg)
            .expect("a picture");

        bytes.into_inner()
    }

    #[test]
    fn only_what_is_around_the_point_has_to_look_the_same() {
        let button = |x: u32, y: u32| (100..160).contains(&x) && (80..110).contains(&y);
        let then = picture(|x, y| if button(x, y) { 40 } else { 240 });
        let elsewhere = picture(|x, y| {
            if button(x, y) {
                40
            } else if x > 220 {
                0
            } else {
                240
            }
        });
        let lit_up = picture(|x, y| if button(x, y) { 60 } else { 240 });
        let gone = picture(|_, _| 240);

        assert!(looks_alike(&then, &then, Some((130, 95))));
        assert!(looks_alike(&then, &elsewhere, Some((130, 95))));
        assert!(looks_alike(&then, &lit_up, Some((130, 95))));
        assert!(!looks_alike(&then, &gone, Some((130, 95))));
        assert!(!looks_alike(&then, b"no picture", Some((130, 95))));
        assert!(looks_alike(&then, &lit_up, None) && !looks_alike(&then, &picture(|_, _| 0), None));
        // At the edge there's less to compare...
        assert!(looks_alike(&then, &then, Some((299, 199))));
    }

    #[test]
    fn a_point_on_the_picture_is_one_on_the_page() {
        let view = View {
            in_sight: "https://example.com/\n1.5\n400\n300\n0\n20".into(),
            width: 800,
            height: 600,
        };

        assert_eq!(view.on_page((0, 599)).expect("on it"), (0.0, 299.0));
        assert!(view.on_page((800, 0)).is_err() && view.on_page((0, 600)).is_err());
    }
}
