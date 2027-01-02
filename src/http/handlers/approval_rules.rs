use laravel::prelude::*;
use laravel::session::Session;
use laravel::validation::invalid;

use super::approval_settings::index;
use crate::actions::approvals;
use crate::actions::audit;
use crate::actions::devices::Login;
use crate::models::{ApprovalRule, ApprovalRulePolicy, Did, Effect, Person, RuleKind, User};
use crate::services::approvals::{Declared, Reach, Site, is_connected};
use crate::services::feed::Feed;

#[laravel::input]
#[validate(authenticated)]
pub struct NewRule {
    pub kind: RuleKind,
    #[validate(required, max_length(2000))]
    pub value: String,
    pub effect: Effect,
}

#[laravel::input]
#[validate(authorize(ApprovalRulePolicy::manage, route))]
pub struct EditRule {
    pub effect: Effect,
}

pub async fn store(
    Authenticated(user): Authenticated<User>,
    session: Session,
    feed: Inject<Feed>,
    Valid(input): Valid<NewRule>,
) -> laravel::Result<Redirect> {
    let value = match input.kind {
        RuleKind::Tool => input.value,
        RuleKind::Site => match Site::typed(&input.value, input.effect) {
            Some(site) => site.to_string(),
            None => invalid!(value => "Enter a site, such as example.com."),
        },
    };

    if !fits(input.kind, &value, input.effect) {
        invalid!(value => "There's no such rule for this tool.");
    }

    Login::of(&session)
        .transaction(async || approvals::set_rule(&user, input.kind, &value, input.effect).await)
        .await?;
    feed.person_changed(&user);

    audit::by(&user, Did::RuleMade)
        .detail(audit::effect(input.effect))
        .save()
        .await?;

    Ok(redirect!(index))
}

pub async fn update(
    approval_rule: ApprovalRule,
    session: Session,
    feed: Inject<Feed>,
    Valid(input): Valid<EditRule>,
) -> laravel::Result<Redirect> {
    let person = Person::from(&approval_rule);

    if !fits(approval_rule.kind, &approval_rule.value, input.effect) {
        invalid!(effect => "This tool can't be always allowed.");
    }

    Login::of(&session)
        .transaction(async || approvals::change_rule(approval_rule, input.effect).await)
        .await?;
    feed.person_changed(person);

    audit::by(person, Did::RuleChanged)
        .detail(audit::effect(input.effect))
        .save()
        .await?;

    Ok(redirect!(index))
}

pub async fn destroy(
    Authenticated(user): Authenticated<User>,
    approval_rule: ApprovalRule,
    feed: Inject<Feed>,
) -> laravel::Result<Redirect> {
    user.authorize(ApprovalRulePolicy::manage, &approval_rule).await?;

    let effect = approval_rule.effect;
    approval_rule.delete().await?;
    feed.person_changed(&user);

    audit::by(&user, Did::RuleDeleted)
        .detail(audit::effect(effect))
        .save()
        .await?;

    Ok(redirect!(index))
}

/// Whether a rule would do anything. A tool that only looks never asks, and one that saves for later
/// keeps its check, so allowing those means nothing. A connected tool is allowed with its own rule,
/// which knows its server.
fn fits(kind: RuleKind, value: &str, effect: Effect) -> bool {
    match (kind, Declared::of(value).reach, effect) {
        (RuleKind::Tool, _, Effect::Allow) if is_connected(value) => false,
        (RuleKind::Site, _, _) | (_, Reach::Acts | Reach::Keeps | Reach::Visits(_) | Reach::Searches(_), _) => true,
        (RuleKind::Tool, Reach::Unknown, _) => false,
        (RuleKind::Tool, _, effect) => effect != Effect::Allow,
    }
}
