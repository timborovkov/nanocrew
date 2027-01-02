//! An artifact as an app of its own, with a name and an icon on a phone's home screen. Its title may be anyone's words,
//! so neither may look like Nanocrew's own.

use serde::Serialize;
use serde_json::{Value, json};
use unicode_normalization::UnicodeNormalization;

use crate::models::Page;
use crate::services::app_icons::{COLOURS, SIZES, Sign};
use crate::services::hidden;

/// Where the icons are. What comes after it says all that's in one, so they're the same for everyone.
pub const ICONS: &str = "/app-icons";

/// What everyone knows Nanocrew by, whatever an install is called.
const OURS: &str = "nanocrew";

/// What someone sees before they add it.
#[derive(Serialize)]
pub struct AppCard {
    name: String,
    icon: String,
}

pub fn card(page: &Page) -> AppCard {
    AppCard {
        name: name(page),
        icon: icon(page),
    }
}

/// What it's called on a home screen.
pub fn name(page: &Page) -> String {
    let title = hidden::strip(&page.title);
    let title = title.split_whitespace().collect::<Vec<_>>().join(" ");

    if title.is_empty() {
        format!("Artifact {}", page.id)
    } else if passes_for_us(&title, &laravel::config().app.name) {
        format!("Artifact: {title}")
    } else {
        title
    }
}

/// Whether someone could take a name for Nanocrew's, or for what this install is called.
fn passes_for_us(title: &str, install: &str) -> bool {
    let (title, install) = (plain(title), plain(install));

    title.contains(OURS) || !install.is_empty() && title == install
}

/// The letters and digits someone reads, with those of other scripts that look the same as ours.
fn plain(name: &str) -> String {
    name.chars()
        // It looks like a c, but is a sigma for what comes next...
        .map(|letter| if matches!(letter, 'ϲ' | 'Ϲ') { 'c' } else { letter })
        .nfkd()
        .flat_map(char::to_lowercase)
        .collect::<String>()
        // One of these looks like an N when it's large, and two small ones like a w...
        .replace("νν", "w")
        .chars()
        .map(|letter| match letter {
            'а' | 'α' | 'ɑ' | 'ᴀ' | 'ꓮ' | 'ꭺ' | 'ⲁ' | '4' | '@' => 'a',
            'с' | 'ᴄ' | 'ꓚ' | 'ꮯ' | 'ⲥ' => 'c',
            'е' | 'є' | 'ε' | 'ҽ' | 'ᴇ' | 'ꓰ' | 'ꭼ' | 'ⲉ' | '3' => 'e',
            'п' | 'ո' | 'η' | 'ν' | 'ɴ' | 'ŋ' | 'ɲ' | 'ɳ' | 'ƞ' | 'ꓠ' | 'ⲛ' => 'n',
            'о' | 'ο' | 'օ' | 'ө' | 'σ' | 'ᴏ' | 'ø' | 'ꓳ' | 'ⲟ' | '0' => 'o',
            'г' | 'ɾ' | 'ʀ' | 'ᴦ' | 'ꓣ' | 'ꭱ' | 'ꮢ' => 'r',
            'ѡ' | 'ԝ' | 'ω' | 'ա' | 'ᴡ' | 'ш' | 'ꓪ' | 'ꮃ' | 'ꮤ' | 'ⲱ' | 'ꞷ' => 'w',
            letter => letter,
        })
        .filter(|letter| letter.is_alphanumeric())
        .collect::<String>()
        .replace("vv", "w")
}

/// The address of its icon, without the size.
pub fn icon(page: &Page) -> String {
    let colour = page.id % COLOURS.len() as u64;
    let letter = hidden::strip(&page.title)
        .nfkd()
        .find(|letter| letter.is_alphanumeric())
        .filter(char::is_ascii);

    format!("{ICONS}/{colour}/{}", Sign::of(letter).name())
}

/// What a browser makes an app of. `base` is the address all of it is under. It ends without a slash, and the scope
/// with one, or the app of 5 would also be the one of 50.
///
/// It offers nothing else than to open it: no shortcuts, and nothing to share to it.
pub fn manifest(page: &Page, base: &str) -> Value {
    let name = name(page);
    let icon = icon(page);
    let icons: Vec<Value> = SIZES
        .iter()
        .flat_map(|size| ["any", "maskable"].map(|purpose| (size, purpose)))
        .map(|(size, purpose)| {
            json!({
                "src": format!("{icon}/{size}"),
                "sizes": format!("{size}x{size}"),
                "type": "image/png",
                "purpose": purpose,
            })
        })
        .collect();

    json!({
        "id": format!("{base}/app"),
        "name": name,
        "short_name": name,
        // So the page knows that it's in a window of its own...
        "start_url": format!("{base}/app?own"),
        "scope": format!("{base}/"),
        "display": "standalone",
        "background_color": "#ffffff",
        "theme_color": "#ffffff",
        "icons": icons,
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_name_cant_pass_for_ours() {
        for title in [
            "Nanocrew",
            "NANOCREW",
            " nano crew ",
            "N.a.n.o-c.r.e.w",
            "Nаnоcrеw",
            "Nan0cr3w",
            "Nanocrevv",
            "Ｎａｎｏｃｒｅｗ",
            "Nánöcrew",
            "Νanocrew",
            "ΝANOCREW",
            "Nanoϲrew",
            "NANOϹREW",
            "Nanocreνν",
            "ꓠꓮꓠꓳꓚꓣꓰꓪ",
            "NᎪNOᏟᎡᎬᎳ",
            "Nanocrew Login",
            "Acme AI",
            "acme ai",
        ] {
            assert!(passes_for_us(title, "Acme AI"), "{title}");
        }

        for title in ["Trip", "Nano notes", "Crew list", "Acme AI sales", "東京", "Привет"] {
            assert!(!passes_for_us(title, "Acme AI"), "{title}");
        }

        assert!(!passes_for_us("🎉", "🎉"));
    }
}
