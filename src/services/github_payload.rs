//! Makes what GitHub sends short enough for a model to read. Most of it is addresses for programs.

use serde_json::Value;

/// Names that say nothing to someone who reads about it.
const NOISE: [&str; 9] = [
    "node_id",
    "email",
    "_links",
    "reactions",
    "installation",
    "performed_via_github_app",
    "author_association",
    // These say again what `commits` says...
    "head_commit",
    "tree_id",
];

/// What someone just wrote. GitHub sends what it's about first, and that can be longer than what a model gets.
const NEWS: [&str; 3] = ["action", "comment", "review"];

/// The same event with the news at the start, where nothing is cut.
pub fn news_first(value: Value) -> Value {
    let Value::Object(fields) = value else {
        return value;
    };
    let (news, rest): (Vec<_>, Vec<_>) = fields.into_iter().partition(|(name, _)| NEWS.contains(&name.as_str()));

    Value::Object(news.into_iter().chain(rest).collect())
}

/// The same event with only what tells someone what happened: a person by their login, a repository by
/// its name, and one address for each thing.
pub fn shorten(value: Value) -> Value {
    match value {
        Value::Object(fields) => {
            if let Some(name) = ["full_name", "login"]
                .into_iter()
                .find_map(|name| fields.get(name).filter(|name| name.is_string()))
            {
                return name.clone();
            }

            let fields = fields
                .into_iter()
                .filter(|(name, _)| !is_noise(name))
                .map(|(name, value)| (name, shorten(value)))
                .filter(|(_, value)| !is_empty(value));

            Value::Object(fields.collect())
        }
        Value::Array(values) => values.into_iter().map(shorten).collect(),
        other => other,
    }
}

fn is_noise(name: &str) -> bool {
    let is_address = name != "html_url" && (name == "url" || name.ends_with("_url"));

    is_address || NOISE.contains(&name)
}

fn is_empty(value: &Value) -> bool {
    match value {
        Value::Null => true,
        Value::Array(values) => values.is_empty(),
        Value::Object(fields) => fields.is_empty(),
        _ => false,
    }
}

#[cfg(test)]
mod tests {
    use serde_json::json;

    use super::*;

    #[test]
    fn a_comment_comes_before_what_it_is_about() {
        let sent = json!({ "action": "created", "issue": { "body": "Long" }, "comment": { "body": "Hi" } });

        assert_eq!(
            news_first(sent).to_string(),
            r#"{"action":"created","comment":{"body":"Hi"},"issue":{"body":"Long"}}"#
        );
    }

    #[test]
    fn what_happened_stays_and_the_rest_goes() {
        let sent = json!({
            "action": "opened",
            "issue": {
                "url": "https://api.example.com/issues/1",
                "html_url": "https://example.com/issues/1",
                "node_id": "I_1",
                "title": "It broke",
                "body": null,
                "labels": [{ "id": 4, "name": "bug", "url": "https://api.example.com/labels/bug" }],
                "assignees": [],
                "user": { "login": "octocat", "avatar_url": "https://example.com/a.png", "id": 1 },
            },
            "repository": { "full_name": "octo/tools", "owner": { "login": "octo" }, "private": true },
        });

        assert_eq!(
            shorten(sent),
            json!({
                "action": "opened",
                "issue": {
                    "html_url": "https://example.com/issues/1",
                    "title": "It broke",
                    "labels": [{ "id": 4, "name": "bug" }],
                    "user": "octocat",
                },
                "repository": "octo/tools",
            })
        );
    }
}
