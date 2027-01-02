//! Reads public repositories on GitHub without an account, and says which ones someone with a token has.

use std::time::Duration;

use futures_util::StreamExt;
use futures_util::future::try_join_all;
use laravel::http::client::reqwest::Url;
use laravel::http::client::{self, StreamedResponse};
use laravel::time::{SignedDuration, Timestamp};
use serde::{Deserialize, Serialize};

use crate::config::services::GitHub as Settings;
use crate::services::addresses::Address;

const TIMEOUT: Duration = Duration::from_secs(20);

/// A list of every file in a large repository is a few megabytes.
const MAX_LIST_BYTES: usize = 8_000_000;

/// The most repositories that are listed for someone, those with the latest work first.
const MAX_PAGES: usize = 10;
const PER_PAGE: usize = 100;

/// How many parts of a link can be the branch's name, because one can have a `/` in it.
const MAX_BRANCH_PARTS: usize = 4;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Trouble {
    NotALink,
    NotFound,
    /// GitHub only answers so many questions an hour.
    Busy,
    /// It has another name or owner now.
    Moved,
    TooBig,
    /// It doesn't take the token.
    Refused,
    /// It takes the token, which may not do this.
    NotAllowed,
    Unreachable,
}

impl Trouble {
    pub fn explain(self) -> &'static str {
        match self {
            Self::NotALink => "Paste a link to a repository or folder on GitHub, starting with https://github.com/.",
            Self::NotFound => "There’s nothing public at that link. Check it, or make the repository public.",
            Self::Busy => "GitHub wants Nanocrew to slow down. Try again in an hour.",
            Self::Moved => "That repository has moved. Open it on GitHub and paste its new link.",
            Self::TooBig => "That repository is too big to look through.",
            Self::Refused => "GitHub doesn’t take your token any more. Enter a new one in Settings, under Apps.",
            Self::NotAllowed => "Your token for GitHub may not do this. Give it the permission on GitHub.",
            Self::Unreachable => "Nanocrew couldn’t reach GitHub. Try again.",
        }
    }
}

/// A link someone pasted.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Link {
    /// `owner/name`.
    pub repository: String,
    /// The branch and then the folder. Only GitHub knows where one ends.
    rest: Vec<String>,
}

impl Link {
    pub fn parse(text: &str) -> Result<Self, Trouble> {
        let text = text.trim();
        let with_scheme = if text.contains("://") {
            text.to_owned()
        } else {
            format!("https://{text}")
        };
        let url = Url::parse(&with_scheme).map_err(|_| Trouble::NotALink)?;
        let is_github = matches!(url.host_str(), Some("github.com" | "www.github.com"));

        if !is_github || url.scheme() != "https" || url.port().is_some() || !url.username().is_empty() {
            return Err(Trouble::NotALink);
        }

        let parts: Vec<String> = url
            .path_segments()
            .into_iter()
            .flatten()
            .filter(|part| !part.is_empty())
            .map(decode)
            .collect::<Option<_>>()
            .ok_or(Trouble::NotALink)?;
        let [owner, name, rest @ ..] = parts.as_slice() else {
            return Err(Trouble::NotALink);
        };
        let repository = format!("{owner}/{}", name.strip_suffix(".git").unwrap_or(name));
        let rest = match rest {
            [] => Vec::new(),
            [kind, rest @ ..] if (kind == "tree" || kind == "blob") && !rest.is_empty() => rest.to_vec(),
            _ => return Err(Trouble::NotALink),
        };

        if !is_repository(&repository) || rest.iter().any(|part| !is_part(part)) {
            return Err(Trouble::NotALink);
        }

        Ok(Self { repository, rest })
    }
}

fn decode(part: &str) -> Option<String> {
    let bytes = part.as_bytes();
    let mut decoded = Vec::new();
    let mut at = 0;

    while let Some(&byte) = bytes.get(at) {
        if byte == b'%' {
            let digits = part.get(at + 1..at + 3)?;
            decoded.push(u8::from_str_radix(digits, 16).ok()?);
            at += 3;
        } else {
            decoded.push(byte);
            at += 1;
        }
    }

    String::from_utf8(decoded).ok()
}

/// One part of a path that can't lead anywhere else.
fn is_part(part: &str) -> bool {
    !part.is_empty()
        && part != "."
        && part != ".."
        && !part.contains(['/', '\\'])
        && !part.chars().any(char::is_control)
}

pub fn is_repository(text: &str) -> bool {
    let is_name = |name: &str| is_part(name) && name.chars().all(|c| c.is_ascii_alphanumeric() || "-_.".contains(c));

    text.len() <= 200
        && text
            .split_once('/')
            .is_some_and(|(owner, name)| is_name(owner) && is_name(name))
}

/// Whether this names one commit for good, unlike a branch.
pub fn is_revision(text: &str) -> bool {
    matches!(text.len(), 40 | 64) && text.chars().all(|c| c.is_ascii_hexdigit())
}

/// A commit, and what the link said about how to get there.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Found {
    /// Nothing for the main one.
    pub branch: Option<String>,
    pub folder: String,
    pub revision: String,
}

/// Something in a repository. Its path is GitHub's word for it, so check that before it's used.
#[derive(Clone, Debug, PartialEq, Eq, Deserialize)]
pub struct Item {
    pub path: String,
    mode: String,
    #[serde(rename = "type")]
    kind: String,
    #[serde(default)]
    pub size: usize,
}

impl Item {
    pub fn is_folder(&self) -> bool {
        self.kind == "tree"
    }

    /// Whether it's the file itself, rather than a link to something else or another repository.
    pub fn is_file(&self) -> bool {
        self.kind == "blob" && self.mode.starts_with("100")
    }
}

/// Find the commit a link leads to now.
pub async fn locate(link: &Link) -> Result<Found, Trouble> {
    if link.rest.is_empty() {
        return Ok(Found {
            branch: None,
            folder: String::new(),
            revision: latest(&link.repository, None).await?,
        });
    }

    for parts in 1..=link.rest.len().min(MAX_BRANCH_PARTS) {
        let (branch, folder) = link.rest.split_at(parts);
        let branch = branch.join("/");

        match latest(&link.repository, Some(&branch)).await {
            Ok(revision) => {
                return Ok(Found {
                    branch: Some(branch),
                    folder: folder.join("/"),
                    revision,
                });
            }
            Err(Trouble::NotFound) => {}
            Err(trouble) => return Err(trouble),
        }
    }

    Err(Trouble::NotFound)
}

/// The commit a branch is at now.
pub async fn latest(repository: &str, branch: Option<&str>) -> Result<String, Trouble> {
    let path = format!("repos/{repository}/commits/{}", branch.unwrap_or("HEAD"));
    let url = join(&settings().api, &path)?;
    let bytes = get(url, "application/vnd.github.sha", MAX_LIST_BYTES).await?;

    String::from_utf8(bytes)
        .ok()
        .map(|revision| revision.trim().to_owned())
        .filter(|revision| is_revision(revision))
        .ok_or(Trouble::Unreachable)
}

/// Everything in a repository at one commit.
pub async fn list(repository: &str, revision: &str) -> Result<Vec<Item>, Trouble> {
    #[derive(Deserialize)]
    struct Tree {
        tree: Vec<Item>,
        #[serde(default)]
        truncated: bool,
    }

    let mut url = join(&settings().api, &format!("repos/{repository}/git/trees/{revision}"))?;
    url.set_query(Some("recursive=1"));
    let bytes = get(url, "application/vnd.github+json", MAX_LIST_BYTES).await?;
    let tree: Tree = serde_json::from_slice(&bytes).map_err(|_| Trouble::Unreachable)?;

    // A part of it could leave out what matters...
    if tree.truncated {
        return Err(Trouble::TooBig);
    }

    Ok(tree.tree)
}

/// One file at one commit.
pub async fn read(repository: &str, revision: &str, path: &str, limit: usize) -> Result<Vec<u8>, Trouble> {
    let url = join(&settings().raw, &format!("{repository}/{revision}/{path}"))?;

    get(url, "*/*", limit).await
}

/// A repository that someone's token can see.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Repository {
    #[serde(rename(deserialize = "full_name"))]
    pub name: String,
    pub private: bool,
}

/// The repositories a token can see, those with the latest work first.
pub async fn repositories(token: &str) -> Result<Vec<Repository>, Trouble> {
    let mut found = page_of_repositories(token, 1).await?;

    // Most people have fewer, so nobody else waits for the rest...
    if found.len() == PER_PAGE {
        for page in try_join_all((2..=MAX_PAGES).map(|page| page_of_repositories(token, page))).await? {
            found.extend(page);
        }
    }

    found.retain(|repository| is_repository(&repository.name));

    Ok(found)
}

async fn page_of_repositories(token: &str, page: usize) -> Result<Vec<Repository>, Trouble> {
    let mut url = join(&settings().api, "user/repos")?;
    url.set_query(Some(&format!("sort=pushed&per_page={PER_PAGE}&page={page}")));
    let body = get_as(Some(token), url, "application/vnd.github+json", MAX_LIST_BYTES).await?;

    serde_json::from_slice(&body).map_err(|_| Trouble::Unreachable)
}

/// When a token ends, if GitHub says so. It only does for one that ends at all.
pub async fn ends(token: &str) -> Result<Option<Timestamp>, Trouble> {
    let asking = open(
        Some(token),
        join(&settings().api, "user")?,
        "application/vnd.github+json",
    );
    let response = tokio::time::timeout(TIMEOUT, asking)
        .await
        .map_err(|_| Trouble::Unreachable)??;

    Ok(response
        .header("github-authentication-token-expiration")
        .and_then(read_end)
        // It was sometimes only the time of the answer, and a token that's taken can't be over...
        .filter(|at| *at > laravel::now().timestamp() + SignedDuration::from_mins(10)))
}

/// Such as `2027-03-01 10:00:00 UTC`, or with `+0200` at the end.
fn read_end(text: &str) -> Option<Timestamp> {
    let text = text.trim().replace(" UTC", " +0000");

    ["%Y-%m-%d %H:%M:%S %z", "%Y-%m-%d %H:%M:%S %:z"]
        .iter()
        .find_map(|format| Timestamp::strptime(format, &text).ok())
        .or_else(|| text.parse().ok())
}

pub(super) fn settings() -> Settings {
    laravel::config().section::<Settings>().clone()
}

/// Each part is encoded on its own, so none can start a query or lead somewhere else.
pub(super) fn join(base: &str, path: &str) -> Result<Url, Trouble> {
    let mut url = Url::parse(base).map_err(|_| Trouble::Unreachable)?;

    if !path.split('/').all(is_part) {
        return Err(Trouble::NotFound);
    }

    url.path_segments_mut()
        .map_err(|()| Trouble::Unreachable)?
        .pop_if_empty()
        .extend(path.split('/'));

    Ok(url)
}

async fn get(url: Url, accept: &str, limit: usize) -> Result<Vec<u8>, Trouble> {
    get_as(None, url, accept, limit).await
}

pub(super) async fn get_as(token: Option<&str>, url: Url, accept: &str, limit: usize) -> Result<Vec<u8>, Trouble> {
    let sent = async {
        let mut chunks = open(token, url, accept).await?.chunks();
        let mut body = Vec::new();

        while let Some(chunk) = chunks.next().await {
            body.extend_from_slice(&chunk.map_err(|_| Trouble::Unreachable)?);

            if body.len() > limit {
                return Err(Trouble::TooBig);
            }
        }

        Ok(body)
    };

    tokio::time::timeout(TIMEOUT, sent)
        .await
        .unwrap_or(Err(Trouble::Unreachable))
}

async fn open(token: Option<&str>, url: Url, accept: &str) -> Result<StreamedResponse, Trouble> {
    // Another address comes from whoever runs this install, who may use their own network...
    let is_usual = matches!(url.host_str(), Some("api.github.com" | "raw.githubusercontent.com"));
    let address = Address::parse_endpoint(url.as_str(), !is_usual).map_err(|_| Trouble::Unreachable)?;
    let (name, value) = address.guard();

    let mut request = client::get(&address.url)
        .header(name, value)
        .header("accept", accept)
        .header("user-agent", "nanocrew");

    if let Some(token) = token {
        request = request.header("authorization", format!("Bearer {token}"));
    }

    let response = request.stream().await.map_err(|_| Trouble::Unreachable)?;

    match response.status().as_u16() {
        200 => {}
        401 => return Err(Trouble::Refused),
        // Whoever has the old name next could put something else there, so its owner looks again...
        300..=399 => return Err(Trouble::Moved),
        // GitHub says the same when it wants us to slow down, but then also until when...
        403 if token.is_some()
            && response.header("retry-after").is_none()
            && response.header("x-ratelimit-remaining") != Some("0") =>
        {
            return Err(Trouble::NotAllowed);
        }
        403 | 429 => return Err(Trouble::Busy),
        // GitHub says 422 for a branch that isn't there...
        400..=499 => return Err(Trouble::NotFound),
        _ => return Err(Trouble::Unreachable),
    }

    Ok(response)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_link_leads_to_one_repository_on_github() {
        for (text, repository, rest) in [
            ("https://github.com/acme/skills", "acme/skills", vec![]),
            (" github.com/acme/skills.git ", "acme/skills", vec![]),
            (
                "https://www.github.com/acme/skills/tree/main/a%20b/c/?tab=readme#top",
                "acme/skills",
                vec!["main", "a b", "c"],
            ),
            (
                "https://github.com/acme/skills/blob/main/c/SKILL.md",
                "acme/skills",
                vec!["main", "c", "SKILL.md"],
            ),
        ] {
            let link = Link::parse(text).expect(text);

            assert_eq!(
                (link.repository.as_str(), link.rest),
                (repository, rest.into_iter().map(str::to_owned).collect())
            );
        }

        for text in [
            "",
            "acme/skills",
            "http://github.com/acme/skills",
            "https://github.com/acme",
            "https://github.com.evil.test/acme/skills",
            "https://github.com@evil.test/acme/skills",
            "https://github.com:8443/acme/skills",
            "https://evil.test/github.com/acme/skills",
            "https://gist.github.com/acme/skills",
            "https://github.com/acme/skills/issues",
            "https://github.com/acme/skills/tree/main/%2e%2e%2f/x",
            "https://github.com/acme/skills/tree/main/a%2Fb",
            "https://github.com/ac%3Fme/skills",
            "https://github.com/acme/skills/tree/%zz",
        ] {
            assert_eq!(Link::parse(text), Err(Trouble::NotALink), "{text}");
        }
    }

    #[test]
    fn a_path_stays_a_path() {
        let join = |path| join("https://raw.example.com/base/", path).map(|url| url.to_string());

        assert_eq!(
            join("a/b?c#d/e f.md").as_deref(),
            Ok("https://raw.example.com/base/a/b%3Fc%23d/e%20f.md")
        );

        for path in ["a/../b", "a//b", "../b", "."] {
            assert_eq!(join(path), Err(Trouble::NotFound));
        }
    }
}
