//! Sites that turn programs away from their pages, and have an official way in for them: an API or a
//! feed of their own, open to everyone.

use std::fmt::Write as _;
use std::time::{Duration, Instant};

use futures_util::future::BoxFuture;
use laravel::http::client::reqwest::Url;
use roxmltree::{Document, Node};
use serde_json::Value;

use super::page_text::{self, PageText};

const ANSWERS: usize = 10;
const CONTENT: (&str, &str) = ("http://purl.org/rss/1.0/modules/content/", "encoded");

/// Fetches an address, or brings nothing when that fails.
pub trait Get<'a>: Fn(String) -> BoxFuture<'a, Option<Vec<u8>>> + Send + Sync {}

impl<'a, F: Fn(String) -> BoxFuture<'a, Option<Vec<u8>>> + Send + Sync> Get<'a> for F {}

/// Read a page through its site's API or feed. None if the site has none for this page, so it's read like any other.
pub async fn read(page: &Url, get: impl Get<'_>) -> Option<PageText> {
    let host = page.host_str()?.trim_start_matches("www.");
    let path: Vec<&str> = page.path_segments()?.filter(|part| !part.is_empty()).collect();

    match (host, path.as_slice()) {
        ("npmjs.com", ["package", name @ ..]) => npm(name, get).await,
        ("pypi.org", ["project", name]) => pypi(get(format!("https://pypi.org/pypi/{name}/json")).await?),
        ("pypi.org", ["project", name, version]) => {
            pypi(get(format!("https://pypi.org/pypi/{name}/{version}/json")).await?)
        }
        ("crates.io", ["crates", name]) => crates(name, None, get).await,
        ("crates.io", ["crates", name, version]) => crates(name, Some(version), get).await,
        (_, ["questions" | "q", id, ..]) if is_stack_exchange(host) && is_number(id) => question(host, id, get).await,
        ("medium.com", ["tag", tag]) => list_posts(&get(format!("https://medium.com/feed/tag/{tag}")).await?),
        ("medium.com", [by, post]) => find_post(&get(format!("https://medium.com/feed/{by}")).await?, post),
        (_, [post]) if host.ends_with(".medium.com") => find_post(&get(format!("https://{host}/feed")).await?, post),
        _ => None,
    }
}

/// Where the same page is to be had as plain text, or as a page and not as a PDF.
pub fn elsewhere(page: &Url) -> Option<String> {
    let host = page.host_str()?.trim_start_matches("www.");
    let path: Vec<&str> = page.path_segments()?.collect();

    match (host, path.as_slice()) {
        ("github.com", [owner, repository, "blob", file @ ..]) if file.len() > 1 => Some(format!(
            "https://github.com/{owner}/{repository}/raw/{}",
            file.join("/")
        )),
        ("arxiv.org", ["pdf", paper @ ..]) if !paper.is_empty() => {
            let paper = paper.join("/");

            Some(format!("https://arxiv.org/html/{}", paper.trim_end_matches(".pdf")))
        }
        _ => None,
    }
}

async fn npm(name: &[&str], get: impl Get<'_>) -> Option<PageText> {
    let (name, rest) = match name {
        [scope, name, rest @ ..] if scope.starts_with('@') || scope.starts_with("%40") => {
            (format!("{scope}/{name}"), rest)
        }
        [name, rest @ ..] => ((*name).to_owned(), rest),
        [] => return None,
    };
    let wanted = match rest {
        [] => None,
        ["v", version] => Some(*version),
        _ => return None,
    };
    let registry = format!("https://registry.npmjs.org/{name}");

    // All of a package has its readme, but is too much for some...
    let all: Option<Value> = match wanted {
        None => get(registry.clone())
            .await
            .and_then(|all| serde_json::from_slice(&all).ok()),
        Some(_) => None,
    };
    let latest = all.as_ref().and_then(|all| {
        let version = all["dist-tags"]["latest"].as_str()?;

        all["versions"].get(version).cloned()
    });
    let version: Value = match latest {
        Some(latest) => latest,
        None => {
            let one = get(format!("{registry}/{}", wanted.unwrap_or("latest"))).await?;

            serde_json::from_slice(&one).ok()?
        }
    };
    let all = all.unwrap_or_default();
    let needs = version["dependencies"].as_object().map(|needs| {
        let needs = needs
            .iter()
            .map(|(name, range)| format!("{name} {}", range.as_str().unwrap_or_default()));

        needs.collect::<Vec<_>>().join(", ")
    });

    package(
        &version,
        &[
            ("License", said(&version["license"])),
            ("Published", said(&all["time"][said(&version["version"])])),
            ("Homepage", said(&version["homepage"])),
            ("Repository", said(&version["repository"]["url"])),
            ("Depends on", needs.as_deref().unwrap_or_default()),
        ],
        said(&all["readme"]),
    )
}

fn pypi(answer: Vec<u8>) -> Option<PageText> {
    let answer: Value = serde_json::from_slice(&answer).ok()?;
    let info = &answer["info"];
    let license = [&info["license_expression"], &info["license"]]
        .into_iter()
        .map(said)
        // Some have the whole text there...
        .find(|license| !license.is_empty() && license.len() < 100);
    let needs = info["requires_dist"].as_array().map(|needs| {
        let needs = needs.iter().filter_map(Value::as_str);

        needs.collect::<Vec<_>>().join(", ")
    });
    let mut facts = vec![
        ("License", license.unwrap_or_default()),
        ("Published", said(&answer["urls"][0]["upload_time_iso_8601"])),
        ("Python", said(&info["requires_python"])),
        ("Depends on", needs.as_deref().unwrap_or_default()),
    ];
    facts.extend(
        info["project_urls"]
            .as_object()
            .into_iter()
            .flatten()
            .map(|(name, address)| (name.as_str(), said(address))),
    );

    package(info, &facts, said(&info["description"]))
}

async fn crates(name: &str, version: Option<&str>, get: impl Get<'_>) -> Option<PageText> {
    let address = format!("https://crates.io/api/v1/crates/{name}");
    let answer: Value = serde_json::from_slice(&get(address.clone()).await?).ok()?;
    let about = &answer["crate"];
    let wanted = version.unwrap_or_else(|| said(&about["default_version"]));
    let version = answer["versions"]
        .as_array()?
        .iter()
        .find(|version| said(&version["num"]) == wanted)?;
    let readme = get(format!("{address}/{wanted}/readme")).await.unwrap_or_default();
    let mut shown = about.clone();
    shown["version"] = wanted.into();

    package(
        &shown,
        &[
            ("License", said(&version["license"])),
            ("Published", said(&version["created_at"])),
            ("Rust", said(&version["rust_version"])),
            ("Homepage", said(&about["homepage"])),
            ("Documentation", said(&about["documentation"])),
            ("Repository", said(&about["repository"])),
        ],
        &plain(&String::from_utf8_lossy(&readme)),
    )
}

fn package(package: &Value, facts: &[(&str, &str)], readme: &str) -> Option<PageText> {
    let name = Some(said(&package["name"])).filter(|name| !name.is_empty())?;
    let title = format!("{name} {}", said(&package["version"]));
    let about = [&package["description"], &package["summary"]]
        .into_iter()
        .map(said)
        // PyPI has the readme there...
        .find(|about| !about.is_empty() && *about != readme)
        .unwrap_or_default();
    let mut text = format!("# {title}\n\n{about}\n\n");

    for (name, fact) in facts.iter().filter(|(_, fact)| !fact.is_empty()) {
        let _ = writeln!(text, "- {name}: {fact}");
    }

    let _ = write!(text, "\n{}", readme.trim());

    Some(PageText {
        title,
        text,
        ..PageText::default()
    })
}

fn is_stack_exchange(host: &str) -> bool {
    ["stackoverflow.com", "superuser.com", "serverfault.com", "askubuntu.com"].contains(&host)
        || host.ends_with(".stackexchange.com")
}

fn is_number(text: &str) -> bool {
    !text.is_empty() && text.bytes().all(|byte| byte.is_ascii_digit())
}

async fn question(host: &str, id: &str, get: impl Get<'_>) -> Option<PageText> {
    let address = format!("https://api.stackexchange.com/2.3/questions/{id}");
    let asked = get(format!("{address}?site={host}&filter=withbody")).await?;
    let asked: Value = serde_json::from_slice(&asked).ok()?;
    let asked = asked["items"].get(0)?;
    let answers = get(format!(
        "{address}/answers?site={host}&filter=withbody&sort=votes&order=desc&pagesize={ANSWERS}"
    ))
    .await?;
    let answers: Value = serde_json::from_slice(&answers).ok()?;
    let answers = answers["items"].as_array()?;
    let title = plain(said(&asked["title"]));
    let mut text = format!("# {title}\n\n{}\n", plain(said(&asked["body"])));

    for answer in answers {
        let accepted = if answer["is_accepted"] == true {
            ", accepted"
        } else {
            ""
        };
        let _ = write!(
            text,
            "\n## Answer with {} votes{accepted}\n\n{}\n",
            answer["score"],
            plain(said(&answer["body"]))
        );
    }

    let all = asked["answer_count"].as_u64().unwrap_or_default();

    if all > answers.len() as u64 {
        let _ = write!(
            text,
            "\nThese are the {} with the most votes, of {all} answers.",
            answers.len()
        );
    }

    Some(PageText {
        title,
        text,
        ..PageText::default()
    })
}

/// A post in the feed of whoever wrote it. That has the latest ones, in full unless they're for members.
fn find_post(feed: &[u8], post: &str) -> Option<PageText> {
    let id = post.rsplit('-').next().filter(|id| id.len() >= 8)?;
    let feed = std::str::from_utf8(feed).ok()?;
    let feed = Document::parse(feed).ok()?;
    let item = feed
        .descendants()
        .filter(|node| node.has_tag_name("item"))
        .find(|item| inside(*item, "guid").ends_with(id))?;
    let title = inside(item, "title").to_owned();
    let text = item
        .children()
        .find(|node| node.has_tag_name(CONTENT))
        .and_then(|content| content.text())
        .map(plain)
        .filter(|text| !text.is_empty())?;

    Some(PageText {
        text: format!("# {title}\n\n{}\n\n{text}", inside(item, "pubDate")),
        title,
        ..PageText::default()
    })
}

fn list_posts(feed: &[u8]) -> Option<PageText> {
    let feed = std::str::from_utf8(feed).ok()?;
    let feed = Document::parse(feed).ok()?;
    let channel = feed.descendants().find(|node| node.has_tag_name("channel"))?;
    let title = inside(channel, "title").to_owned();
    let mut text = format!("# {title}\n");

    for item in channel.children().filter(|node| node.has_tag_name("item")) {
        let _ = write!(
            text,
            "\n## [{}]({})\n\n{}\n\n{}\n",
            inside(item, "title"),
            inside(item, "link"),
            inside(item, "pubDate"),
            plain(inside(item, "description"))
        );
    }

    Some(PageText {
        title,
        text,
        ..PageText::default()
    })
}

fn inside<'a>(node: Node<'a, '_>, name: &str) -> &'a str {
    node.children()
        .find(|child| child.has_tag_name(name))
        .and_then(|child| child.text())
        .unwrap_or_default()
        .trim()
}

fn said(value: &Value) -> &str {
    value.as_str().unwrap_or_default()
}

fn plain(html: &str) -> String {
    page_text::read_all(html, Instant::now() + Duration::from_secs(2)).unwrap_or_default()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn some_pages_are_better_read_somewhere_else() {
        for (page, better) in [
            (
                "https://github.com/a/b/blob/main/src/lib.rs",
                Some("https://github.com/a/b/raw/main/src/lib.rs"),
            ),
            ("https://github.com/a/b", None),
            ("https://github.com/a/b/blob/main", None),
            (
                "https://arxiv.org/pdf/1706.03762v7.pdf",
                Some("https://arxiv.org/html/1706.03762v7"),
            ),
            ("https://arxiv.org/abs/1706.03762", None),
            ("https://example.com/a/b/blob/main/c", None),
        ] {
            let url = Url::parse(page).expect("an address");
            assert_eq!(elsewhere(&url).as_deref(), better, "{page}");
        }
    }
}
