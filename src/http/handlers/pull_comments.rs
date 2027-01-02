use laravel::prelude::*;
use laravel::validation::invalid;

use crate::actions::groups;
use crate::actions::pull_comments::{self, NewPullComment, Refused};
use crate::models::{Group, GroupPolicy, Nano, Person, PullRequest, PullRequestPolicy, User};
use crate::services::feed::Feed;
use crate::services::pull_requests::is_on_github;

#[laravel::input]
#[validate(authorize(PullRequestPolicy::comment, route))]
pub struct NewPullComments {
    /// What they want to say about all of it.
    #[validate(max_length(20000))]
    pub message: Option<String>,
    #[validate(max_items(50).message("Send at most :max comments at a time."))]
    pub comments: Vec<NewPullComment>,
    /// The latest commit they know of. Left out once they want it sent though GitHub couldn't be asked.
    #[validate(max_length(64))]
    pub seen: Option<String>,
    /// The group they have it open in, if it isn't the nano's own chat.
    pub group: Option<u64>,
}

/// Send the nano that showed a pull request what someone wrote about its lines, as one message.
pub async fn store(
    Authenticated(user): Authenticated<User>,
    pull_request: PullRequest,
    feed: Inject<Feed>,
    Valid(input): Valid<NewPullComments>,
) -> laravel::Result<Redirect> {
    // Only what's on GitHub shows its lines here...
    laravel::abort_unless(is_on_github(&pull_request.address), 404)?;
    let nano = Nano::find_or_fail(pull_request.nano_id).await?;

    let group = match input.group {
        Some(id) => {
            let group = Group::find_or_fail(id).await?;
            user.authorize(GroupPolicy::manage, &group).await?;
            let is_there = groups::members(&group).await?.iter().any(|(_, one)| one.id == nano.id);
            laravel::abort_unless(is_there, 404)?;

            Some(group)
        }
        None => None,
    };
    let message = input.message.unwrap_or_default();

    if input.comments.is_empty() {
        invalid!("comments" => "Comment on some lines first.");
    }

    // The button may have been there since before that...
    if nano.archived_at.is_some() {
        invalid!("comments" => "This nano is archived. Restore it first.");
    }

    let sent = pull_comments::send(
        pull_request,
        &nano,
        Person::from(&user),
        group.as_ref(),
        &message,
        &input.comments,
        input.seen.as_deref(),
    )
    .await?;

    match sent {
        Ok(()) => {}
        Err(Refused::Changed) => invalid!("changed" => "This pull request has changed since. Nothing was sent yet."),
        Err(Refused::Unknown(why)) => {
            invalid!("unknown" => format!("Nanocrew can’t tell whether this has changed since. {why}"));
        }
        Err(Refused::Other(problem)) => invalid!("comments" => problem),
    }

    if let Some(group) = group {
        feed.space_changed(group.space_id);
    }

    Ok(Redirect::back())
}
