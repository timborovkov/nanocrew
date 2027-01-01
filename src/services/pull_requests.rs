//! Pull requests: what a link to one says, wherever it is, and how one on GitHub stands.

use std::sync::LazyLock;

use laravel::http::client::reqwest::Url;
use regex::Regex;
use serde::Deserialize;
use serde::de::DeserializeOwned;

use crate::models::{Checks, PullReview, PullState};
use crate::services::github::{Trouble, get_as, is_repository, is_revision, join, settings};

const GITHUB: &str = "github.com";
const MAX_ADDRESS: usize = 500;
/// What GitHub says about one pull request, its reviews or its checks. That's much more than what we read of it.
const MAX_BYTES: usize = 4_000_000;
/// All changed lines are in memory at once while they're read, so whatever is bigger than that isn't shown.
const MAX_CHANGES_BYTES: usize = 3_000_000;
/// GitHub gives this many files at once. Nobody reads more of them beside a chat.
pub const MAX_FILES: usize = 100;

/// The most GitHub gives at once.
const REVIEWS_AT_ONCE: usize = 100;
const MAX_REVIEW_PAGES: usize = 10;

/// Where a pull request is.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Link {
    /// The page people open, without anything after it.
    pub address: String,
    /// `owner/name`. On other sites it can have more parts.
    pub repository: String,
    pub number: u32,
}

impl Link {
    pub fn parse(text: &str) -> Option<Self> {
        let url = Url::parse(text.trim()).ok()?;
        let host = url.host_str()?;

        if !matches!(url.scheme(), "https" | "http") || !url.username().is_empty() || url.password().is_some() {
            return None;
        }

        let parts: Vec<&str> = url.path_segments()?.filter(|part| !part.is_empty()).collect();

        // What a tool returns often has the address for programs too, and people can't read that...
        if host.starts_with("api.") || host != GITHUB && parts.first() == Some(&"api") {
            return None;
        }

        let at = (1..parts.len()).find(|&at| is_kind(host, parts[at - 1]) && number(parts[at]).is_some())?;
        let before = &parts[..at - 1];
        let repository = match before {
            // GitLab puts a dash between the two...
            [repository @ .., "-"] => repository.join("/"),
            // Bitbucket on a server of someone's own...
            ["projects" | "users", owner, "repos", name] => format!("{owner}/{name}"),
            // Azure DevOps...
            [owner, project, "_git", name] => format!("{owner}/{project}/{name}"),
            repository => repository.join("/"),
        };
        let link = Self {
            address: format!("{}/{}", url.origin().ascii_serialization(), parts[..=at].join("/")),
            number: number(parts[at])?,
            repository,
        };
        let is_whole = if host == GITHUB {
            link.is_on_github() && is_repository(&link.repository)
        } else {
            link.repository.contains('/') && link.repository.len() <= 200
        };

        (is_whole && link.address.len() <= MAX_ADDRESS).then_some(link)
    }

    /// The one with this number in a repository on GitHub.
    pub fn on_github(repository: &str, number: u32) -> Self {
        Self {
            address: format!("https://{GITHUB}/{repository}/pull/{number}"),
            repository: repository.to_owned(),
            number,
        }
    }

    pub fn is_on_github(&self) -> bool {
        is_on_github(&self.address)
    }
}

/// Whether Nanocrew can say how the one at this address stands.
pub fn is_on_github(address: &str) -> bool {
    address.strip_prefix("https://github.com/").is_some()
}

/// What each site calls them in an address.
fn is_kind(host: &str, part: &str) -> bool {
    match part {
        "pull" => true,
        // On GitHub that's only a list...
        "pulls" => host != GITHUB,
        "merge_requests" | "pull-requests" | "pullrequest" => host != GITHUB,
        _ => false,
    }
}

fn number(part: &str) -> Option<u32> {
    part.parse().ok().filter(|&number| number > 0)
}

static ADDRESS: LazyLock<Regex> =
    LazyLock::new(|| Regex::new(r#"https?://[^\s"'<>\\()\[\]`]+"#).expect("the pattern is valid"));

/// All that are named in a text, each once.
pub fn links_in(text: &str) -> Vec<Link> {
    let mut found = Vec::new();

    for address in ADDRESS.find_iter(text) {
        if let Some(link) = Link::parse(address.as_str().trim_end_matches(['.', ',', ';', ':', '!', '?']))
            && !found.contains(&link)
        {
            found.push(link);
        }
    }

    found
}

/// How one stands on GitHub.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Seen {
    pub title: String,
    pub state: PullState,
    /// None while GitHub works that out.
    pub conflicts: Option<bool>,
    /// Whether GitHub itself would let someone merge it now, with all that the repository asks for.
    pub can_be_merged: bool,
    pub additions: u32,
    pub deletions: u32,
    pub files: u32,
    /// The commit it's at.
    pub head: String,
    pub branch: String,
    pub into_branch: String,
}

pub async fn read(token: Option<&str>, repository: &str, number: u32) -> Result<Seen, Trouble> {
    #[derive(Deserialize)]
    struct Branch {
        #[serde(rename = "ref")]
        name: String,
        sha: String,
    }

    #[derive(Deserialize)]
    struct Pull {
        title: String,
        state: String,
        #[serde(default)]
        draft: bool,
        #[serde(default)]
        merged: bool,
        mergeable: Option<bool>,
        mergeable_state: Option<String>,
        #[serde(default)]
        additions: u32,
        #[serde(default)]
        deletions: u32,
        #[serde(default)]
        changed_files: u32,
        head: Branch,
        base: Branch,
    }

    let pull: Pull = ask(token, &format!("repos/{repository}/pulls/{number}"), &[], MAX_BYTES).await?;

    Ok(Seen {
        title: pull.title,
        state: match pull.state.as_str() {
            _ if pull.merged => PullState::Merged,
            "open" if pull.draft => PullState::Draft,
            "open" => PullState::Open,
            _ => PullState::Closed,
        },
        conflicts: pull.mergeable.map(|mergeable| !mergeable),
        can_be_merged: pull.mergeable == Some(true)
            && matches!(pull.mergeable_state.as_deref(), Some("clean" | "has_hooks")),
        additions: pull.additions,
        deletions: pull.deletions,
        files: pull.changed_files,
        head: pull.head.sha,
        branch: pull.head.name,
        into_branch: pull.base.name,
    })
}

/// What people said about it, where the last word of each one counts.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Reviewed {
    pub review: Option<PullReview>,
    /// Those that ask for changes, the oldest first.
    pub asking: Vec<Asking>,
}

/// A review that asks for changes. Anyone can write one where the repository is public.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Asking {
    pub id: u64,
    /// None once their account is gone.
    pub login: Option<String>,
}

pub async fn reviews(token: Option<&str>, repository: &str, number: u32) -> Result<Reviewed, Trouble> {
    let mut said: Vec<Said> = Vec::new();

    // GitHub names the oldest first, and the latest count most...
    for page in 1..=MAX_REVIEW_PAGES {
        let more: Vec<Said> = ask(
            token,
            &format!("repos/{repository}/pulls/{number}/reviews"),
            &[("per_page", &REVIEWS_AT_ONCE.to_string()), ("page", &page.to_string())],
            MAX_BYTES,
        )
        .await?;
        let is_last = more.len() < REVIEWS_AT_ONCE;
        said.extend(more);

        if is_last {
            break;
        }
    }

    Ok(settled(&said))
}

#[derive(Deserialize)]
struct Said {
    id: u64,
    /// None once their account is gone.
    user: Option<Reviewer>,
    state: String,
}

#[derive(Deserialize)]
struct Reviewer {
    id: u64,
    login: String,
}

fn settled(said: &[Said]) -> Reviewed {
    let mut last: Vec<&Said> = Vec::new();

    for one in said {
        // A comment takes nothing back...
        if matches!(one.state.as_str(), "APPROVED" | "CHANGES_REQUESTED" | "DISMISSED") {
            let who = |said: &Said| said.user.as_ref().map(|user| user.id);
            last.retain(|other| who(other) != who(one));
            last.push(one);
        }
    }

    let asking: Vec<_> = last
        .iter()
        .filter(|one| one.state == "CHANGES_REQUESTED")
        .map(|one| Asking {
            id: one.id,
            login: one.user.as_ref().map(|user| user.login.clone()),
        })
        .collect();
    let review = if !asking.is_empty() {
        Some(PullReview::ChangesRequested)
    } else if last.iter().any(|one| one.state == "APPROVED") {
        Some(PullReview::Approved)
    } else {
        None
    };

    Reviewed { review, asking }
}

/// Whether someone may write to a repository. What GitHub says beside a review isn't enough: a member of an
/// organization, or someone who was invited, may only be allowed to read.
pub async fn can_write(token: Option<&str>, repository: &str, login: &str) -> Result<bool, Trouble> {
    #[derive(Deserialize)]
    struct Access {
        permission: String,
    }

    let path = format!("repos/{repository}/collaborators/{login}/permission");

    match ask::<Access>(token, &path, &[], MAX_BYTES).await {
        Ok(access) => Ok(matches!(access.permission.as_str(), "admin" | "write")),
        Err(Trouble::NotFound) => Ok(false),
        Err(trouble) => Err(trouble),
    }
}

/// How GitHub Actions went for a commit. A token like the one Nanocrew asks for sees no other checks.
pub async fn checks(token: Option<&str>, repository: &str, head: &str) -> Result<Option<Checks>, Trouble> {
    #[derive(Deserialize)]
    struct Ran {
        workflow_runs: Vec<Workflow>,
    }

    if !is_revision(head) {
        return Err(Trouble::NotFound);
    }

    let ran: Ran = ask(
        token,
        &format!("repos/{repository}/actions/runs"),
        &[("head_sha", head), ("per_page", "50")],
        MAX_BYTES,
    )
    .await?;

    Ok(summed_up(&ran.workflow_runs))
}

#[derive(Deserialize)]
struct Workflow {
    workflow_id: u64,
    /// What started it, such as `push`.
    #[serde(default)]
    event: String,
    status: Option<String>,
    conclusion: Option<String>,
}

/// GitHub names the latest first, and only that one counts for each workflow. One that runs for a push and for the
/// pull request counts twice, as on GitHub.
fn summed_up(runs: &[Workflow]) -> Option<Checks> {
    let mut counted = Vec::new();
    let mut checks = None;

    for run in runs {
        let which = (run.workflow_id, run.event.as_str());

        if counted.contains(&which) {
            continue;
        }

        counted.push(which);
        let one = match (run.status.as_deref(), run.conclusion.as_deref()) {
            (Some("completed"), Some("failure" | "timed_out" | "startup_failure")) => Checks::Failed,
            (Some("completed"), Some("success")) => Checks::Passed,
            // Skipped, or cancelled because a newer one began...
            (Some("completed"), _) => continue,
            _ => Checks::Running,
        };
        checks = checks.max(Some(one));
    }

    checks
}

/// The latest one from a branch of the repository itself, whatever its state.
pub async fn from_branch(token: Option<&str>, repository: &str, branch: &str) -> Result<Option<Link>, Trouble> {
    #[derive(Deserialize)]
    struct Listed {
        number: u32,
    }

    let (owner, _) = repository.split_once('/').ok_or(Trouble::NotFound)?;
    let head = format!("{owner}:{branch}");
    let found: Vec<Listed> = ask(
        token,
        &format!("repos/{repository}/pulls"),
        &[("head", &head), ("state", "all"), ("per_page", "1")],
        MAX_BYTES,
    )
    .await?;

    Ok(found.first().map(|one| Link::on_github(repository, one.number)))
}

/// A file it changes, as GitHub says it.
#[derive(Clone, Debug, PartialEq, Eq, Deserialize)]
pub struct Changed {
    pub filename: String,
    pub previous_filename: Option<String>,
    pub status: String,
    pub additions: u32,
    pub deletions: u32,
    /// Its changed lines. None if there are none, or too many even for GitHub.
    pub patch: Option<String>,
}

/// The first files it changes, with their lines. Nothing keeps any of it.
pub async fn changed(token: Option<&str>, repository: &str, number: u32) -> Result<Vec<Changed>, Trouble> {
    ask(
        token,
        &format!("repos/{repository}/pulls/{number}/files"),
        &[("per_page", &MAX_FILES.to_string())],
        MAX_CHANGES_BYTES,
    )
    .await
}

async fn ask<T: DeserializeOwned>(
    token: Option<&str>,
    path: &str,
    query: &[(&str, &str)],
    limit: usize,
) -> Result<T, Trouble> {
    let mut url = join(&settings().api, path)?;

    if !query.is_empty() {
        url.query_pairs_mut().extend_pairs(query);
    }

    let body = get_as(token, url, "application/vnd.github+json", limit).await?;

    serde_json::from_slice(&body).map_err(|_| Trouble::Unreachable)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_link_says_where_a_pull_request_is() {
        for (text, address, repository, number) in [
            (
                "https://github.com/mara/shop/pull/12/files?w=1#diff-1",
                "https://github.com/mara/shop/pull/12",
                "mara/shop",
                12,
            ),
            (
                "https://gitlab.com/acme/web/shop/-/merge_requests/3/diffs",
                "https://gitlab.com/acme/web/shop/-/merge_requests/3",
                "acme/web/shop",
                3,
            ),
            (
                "https://bitbucket.org/acme/shop/pull-requests/4",
                "https://bitbucket.org/acme/shop/pull-requests/4",
                "acme/shop",
                4,
            ),
            (
                "http://git.home.arpa:3000/mara/shop/pulls/5",
                "http://git.home.arpa:3000/mara/shop/pulls/5",
                "mara/shop",
                5,
            ),
            (
                "https://git.acme.test/projects/WEB/repos/shop/pull-requests/6/overview",
                "https://git.acme.test/projects/WEB/repos/shop/pull-requests/6",
                "WEB/shop",
                6,
            ),
            (
                "https://dev.azure.com/acme/web/_git/shop/pullrequest/7",
                "https://dev.azure.com/acme/web/_git/shop/pullrequest/7",
                "acme/web/shop",
                7,
            ),
        ] {
            let link = Link::parse(text).expect(text);

            assert_eq!(
                (link.address.as_str(), link.repository.as_str(), link.number),
                (address, repository, number)
            );
        }

        for text in [
            "",
            "mara/shop#12",
            "https://github.com/mara/shop",
            "https://github.com/mara/shop/pulls",
            "https://github.com/mara/shop/pull/new/cart",
            "https://github.com/mara/shop/pull/0",
            "https://github.com/mara/shop/issues/12",
            "https://github.com/a/b/c/pull/12",
            "https://github.com/pull/12",
            "http://github.com/mara/shop/pull/12",
            "https://mara@github.com/mara/shop/pull/12",
            "javascript:alert(1)//mara/shop/pull/12",
            "https://api.github.com/repos/mara/shop/pulls/12",
            "https://git.example.com/api/v1/repos/mara/shop/pulls/12",
        ] {
            assert_eq!(Link::parse(text), None, "{text}");
        }

        assert!(!is_on_github("https://github.com.evil.test/mara/shop/pull/12"));
        assert!(!is_on_github("https://github.com:8443/mara/shop/pull/12"));
    }

    #[test]
    fn links_are_found_in_what_a_command_said() {
        let said = r#"remote: Create one by visiting https://github.com/mara/shop/pull/new/cart
            {"url":"https://github.com/mara/shop/pull/12"} See https://github.com/mara/shop/pull/12.
            (https://gitlab.com/mara/shop/-/merge_requests/3)"#;
        let found: Vec<_> = links_in(said).into_iter().map(|link| link.number).collect();

        assert_eq!(found, [12, 3]);
    }

    #[test]
    fn the_last_word_of_each_reviewer_counts() {
        let settled = |said: &[(u64, &str)]| {
            let said: Vec<_> = said
                .iter()
                .map(|&(id, state)| Said {
                    id: 100 + id,
                    user: Some(Reviewer {
                        id,
                        login: format!("reviewer-{id}"),
                    }),
                    state: state.to_owned(),
                })
                .collect();

            settled(&said).review
        };

        assert_eq!(settled(&[]), None);
        assert_eq!(settled(&[(1, "COMMENTED")]), None);
        assert_eq!(
            settled(&[(1, "APPROVED"), (1, "COMMENTED")]),
            Some(PullReview::Approved)
        );
        assert_eq!(
            settled(&[(1, "APPROVED"), (2, "CHANGES_REQUESTED")]),
            Some(PullReview::ChangesRequested)
        );
        assert_eq!(
            settled(&[(2, "CHANGES_REQUESTED"), (2, "APPROVED")]),
            Some(PullReview::Approved)
        );
        assert_eq!(settled(&[(1, "APPROVED"), (1, "DISMISSED")]), None);
    }

    #[test]
    fn one_failed_workflow_is_enough_and_only_the_latest_counts() {
        let run = |workflow_id, event: &str, status: &str, conclusion: Option<&str>| Workflow {
            workflow_id,
            event: event.to_owned(),
            status: Some(status.to_owned()),
            conclusion: conclusion.map(str::to_owned),
        };
        let sum = |runs: &[(u64, &str, Option<&str>)]| {
            let runs: Vec<_> = runs
                .iter()
                .map(|&(workflow_id, status, conclusion)| run(workflow_id, "push", status, conclusion))
                .collect();

            summed_up(&runs)
        };
        let (done, passed, failed) = ("completed", Some("success"), Some("failure"));

        assert_eq!(sum(&[]), None);
        assert_eq!(sum(&[(1, done, Some("skipped"))]), None);
        assert_eq!(sum(&[(1, done, passed), (1, done, failed)]), Some(Checks::Passed));
        assert_eq!(sum(&[(1, done, passed), (2, "queued", None)]), Some(Checks::Running));
        assert_eq!(
            sum(&[(1, "in_progress", None), (2, done, failed), (3, done, passed)]),
            Some(Checks::Failed)
        );

        // Its run for the pull request takes nothing back that the one for the push said...
        let both = [run(1, "pull_request", done, passed), run(1, "push", done, failed)];
        assert_eq!(summed_up(&both), Some(Checks::Failed));
    }
}
