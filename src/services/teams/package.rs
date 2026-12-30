//! The app that has to be added to Teams so that people find the bot. It's only a description and two icons.

use serde_json::json;

use crate::services::zip;

/// Raise it when anything here changes, because Teams only takes a newer one then.
const VERSION: &str = "1.1.0";

const COLOR: &[u8] = include_bytes!("../../../resources/teams/color.png");
const OUTLINE: &[u8] = include_bytes!("../../../resources/teams/outline.png");

/// A .zip to upload in Teams, for the bot with this app id. `url` is where this install is.
pub fn build(app: &str, url: &str) -> Vec<u8> {
    let about = json!({
        "$schema": "https://developer.microsoft.com/json-schemas/teams/v1.19/MicrosoftTeams.schema.json",
        "manifestVersion": "1.19",
        "version": VERSION,
        "id": app,
        "developer": {
            "name": "Nanocrew",
            "websiteUrl": url,
            "privacyUrl": url,
            "termsOfUseUrl": url,
        },
        "name": { "short": "Nanocrew", "full": "Nanocrew" },
        "description": {
            "short": "Write to your nanos.",
            "full": "Write to your nanos on your own Nanocrew. Link your account there first, in Settings, under Messaging.",
        },
        "icons": { "color": "color.png", "outline": "outline.png" },
        "accentColor": "#15171A",
        "bots": [{
            "botId": app,
            "scopes": ["personal", "team", "groupChat"],
            "supportsFiles": false,
            "isNotificationOnly": false,
        }],
        "validDomains": [],
    });

    zip::pack(&[
        ("manifest.json", format!("{about:#}").as_bytes()),
        ("color.png", COLOR),
        ("outline.png", OUTLINE),
    ])
}

#[cfg(test)]
mod tests {
    use serde_json::Value;

    use super::*;
    use crate::services::zip::Zip;

    #[test]
    fn it_can_be_read_and_names_the_bot() {
        let app = "c9e8c047-2a74-40a1-b28a-b162d5f5327c";
        let archive = build(app, "https://crew.test");
        let zip = Zip::open(&archive).expect("an archive");
        let names: Vec<_> = zip.entries().iter().map(|entry| entry.path.as_str()).collect();
        assert_eq!(names, ["manifest.json", "color.png", "outline.png"]);

        let mut room = 1_000_000;
        let read = zip.entries().iter().map(|entry| zip.read(entry, &mut room));
        let files: Vec<_> = read.map(|file| file.expect("a whole file")).collect();
        let about: Value = serde_json::from_slice(&files[0]).expect("a description");
        assert_eq!((&about["id"], &about["bots"][0]["botId"]), (&json!(app), &json!(app)));
        assert_eq!((files[1].as_slice(), files[2].as_slice()), (COLOR, OUTLINE));
    }
}
