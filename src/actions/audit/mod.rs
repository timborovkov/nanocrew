//! What was done here, by whom, and who allowed it.
//!
//! An entry holds numbers and our own words, never what someone wrote, a key or an address. `Record` takes nothing
//! else, so keep it that way: what a thing is called is looked up in `reading`, where it's known who's looking.
//! What nanos do comes in through `calls`, from the gate that every tool starts with.

pub mod calls;
pub mod reading;

use laravel::model::create;
use laravel::time::ToSpan;

use crate::models::{
    About, ApprovalMode, Area, AuditEntry, AuditSetting, Decision, Did, Effect, GuestRole, KeptFor, Memory, Nano,
    NanoRole, Page, PageGuest, Person, ToolRule,
};

/// An entry on its way. Nothing is kept until `save`.
#[derive(Debug)]
#[must_use = "nothing is in the log until it's saved"]
pub struct Record {
    did: Did,
    area: Area,
    space_id: Option<u64>,
    user_id: Option<u64>,
    guest_id: Option<u64>,
    nano_id: Option<u64>,
    run_id: Option<u64>,
    tool: Option<String>,
    decision: Option<Decision>,
    about: Option<(About, u64)>,
    site: Option<String>,
    detail: Option<&'static str>,
    last_name: Option<String>,
    is_private: bool,
}

/// Someone with an account did it.
pub fn by(person: impl Into<Person>, did: Did) -> Record {
    Record {
        user_id: Some(person.into().id()),
        ..by_server(did)
    }
}

/// A guest of an artifact did it.
pub fn by_guest(guest: &PageGuest, did: Did) -> Record {
    Record {
        guest_id: Some(guest.id),
        about: Some((About::Page, guest.page_id)),
        ..by_server(did)
    }
}

/// Nobody we know did it, such as with a command on the server.
pub fn by_server(did: Did) -> Record {
    Record {
        did,
        area: did.area(),
        space_id: None,
        user_id: None,
        guest_id: None,
        nano_id: None,
        run_id: None,
        tool: None,
        decision: None,
        about: None,
        site: None,
        detail: None,
        last_name: None,
        is_private: false,
    }
}

impl Record {
    /// Where it happened. Without one, only whoever did it sees it, and for some also whoever runs the install.
    pub fn in_space(self, space_id: u64) -> Self {
        Self {
            space_id: Some(space_id),
            ..self
        }
    }

    /// Which nano it was about, in the nano's space.
    pub fn on(self, nano: &Nano) -> Self {
        Self {
            nano_id: Some(nano.id),
            ..self.in_space(nano.space_id)
        }
    }

    pub fn about(self, about: About, id: u64) -> Self {
        Self {
            about: Some((about, id)),
            ..self
        }
    }

    /// Which one of a few that we know, such as a mode. Only words of ours fit in here.
    pub fn detail(self, detail: &'static str) -> Self {
        Self {
            detail: Some(detail),
            ..self
        }
    }

    /// An artifact, in the space of the nano that made it.
    pub async fn about_page(self, page: &Page) -> laravel::Result<Self> {
        Ok(self
            .on(&Nano::find_or_fail(page.nano_id).await?)
            .about(About::Page, page.id))
    }

    /// A memory, which is one nano's or the whole space's.
    pub async fn about_memory(self, memory: &Memory) -> laravel::Result<Self> {
        Ok(match memory.nano_id {
            Some(id) => self.on(&Nano::find_or_fail(id).await?),
            None => self.in_space(memory.space_id),
        })
    }

    /// What a nano was called that's about to be gone. It's the only name that stays in here.
    fn called(self, name: &str) -> Self {
        Self {
            last_name: Some(name.to_owned()),
            ..self
        }
    }

    /// Add it, in the transaction that saves what it's about if there's one.
    pub async fn save(self) -> laravel::Result<()> {
        let (about, about_id) = self.about.unzip();

        create!(AuditEntry {
            space_id: self.space_id,
            user_id: self.user_id,
            guest_id: self.guest_id,
            nano_id: self.nano_id,
            run_id: self.run_id,
            area: self.area,
            did: self.did,
            tool: self.tool,
            decision: self.decision,
            about: about,
            about_id: about_id,
            site: self.site,
            detail: self.detail.map(str::to_owned),
            last_name: self.last_name,
            is_private: self.is_private,
            created_at: laravel::now(),
        })
        .await?;

        Ok(())
    }
}

/// How nanos ask, as Settings calls it.
pub const fn mode(mode: Option<ApprovalMode>) -> &'static str {
    match mode {
        Some(ApprovalMode::Ask) => "Ask",
        Some(ApprovalMode::Auto) => "Auto",
        Some(ApprovalMode::Never) => "Never ask",
        None => "the same as for all nanos",
    }
}

pub const fn effect(effect: Effect) -> &'static str {
    match effect {
        Effect::Allow => "always allow",
        Effect::Ask => "always ask",
        Effect::Block => "block",
    }
}

pub const fn tool_rule(rule: Option<ToolRule>) -> &'static str {
    match rule {
        Some(ToolRule::Allow) => "always allow",
        Some(ToolRule::Ask) => "always ask",
        Some(ToolRule::Block) => "block",
        Some(ToolRule::Default) => "the nano’s own way of asking",
        None => "looked at",
    }
}

pub const fn guest_role(role: GuestRole) -> &'static str {
    match role {
        GuestRole::Viewer => "can look",
        GuestRole::Participant => "can use it",
        GuestRole::Editor => "can change it",
        GuestRole::Admin => "admin",
    }
}

pub const fn nano_role(role: NanoRole) -> &'static str {
    match role {
        NanoRole::Viewer => "can look",
        NanoRole::Participant => "can use it",
        NanoRole::Editor => "can change it",
    }
}

/// Someone deletes a nano, in the same transaction.
pub async fn nano_goes(nano: &Nano, by_whom: impl Into<Person>) -> laravel::Result<()> {
    by(by_whom, Did::NanoDeleted).on(nano).called(&nano.name).save().await
}

/// A login that didn't work, for an account there is. Someone may be trying out passwords, and that mustn't fill the
/// log, so it's at most one an hour for each.
pub async fn login_failed(person: Person) -> laravel::Result<()> {
    let hour_ago = laravel::now() - 1_i64.hours();
    let is_known = AuditEntry::query()
        .filter(AuditEntry::user_id.eq(person.id()))
        .filter(AuditEntry::did.eq(Did::LoginFailed))
        .filter(AuditEntry::created_at.gt(hour_ago))
        .exists()
        .await?;

    if is_known {
        return Ok(());
    }

    by(person, Did::LoginFailed).save().await
}

/// A space is gone for good, in the same transaction. That it was deleted stays, for whoever runs the install.
pub async fn space_goes(space_id: u64) -> laravel::Result<()> {
    AuditEntry::query()
        .filter(AuditEntry::space_id.eq(space_id))
        .delete()
        .await?;

    Ok(())
}

pub async fn kept_for() -> laravel::Result<KeptFor> {
    let setting = AuditSetting::query().first().await?;

    Ok(setting.map_or_else(KeptFor::default, |setting| setting.kept_for))
}

/// Keep entries for this long from now on. What's too old by then is gone at once.
pub async fn keep_for(kept_for: KeptFor) -> laravel::Result<()> {
    AuditSetting::query().delete().await?;
    create!(AuditSetting { kept_for: kept_for }).await?;

    forget_old().await
}

/// Delete what's older than whoever runs the install wants to keep.
pub async fn forget_old() -> laravel::Result<()> {
    let Some(days) = kept_for().await?.days() else {
        return Ok(());
    };

    AuditEntry::query()
        .filter(AuditEntry::created_at.lt(laravel::now() - (days * 24).hours()))
        .delete()
        .await?;

    Ok(())
}
