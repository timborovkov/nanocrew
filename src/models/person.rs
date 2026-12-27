use super::{
    ApprovalRule, CallLink, ChatAccount, Exchange, Goal, MailAccount, McpServer, ModelConnection, PushSubscription,
    Question, QueuedMessage, Routine, Run, SpaceMember, Subagent, TelegramAccount, Tidying, UsageRecord, User,
};

/// Whose models, keys, connections, rules and timezone count, and whose yes.
///
/// It only comes from someone who is signed in, or from something that is theirs, such as a run. A nano
/// doesn't have one, because more than one person may ask it for something.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub struct Person(u64);

impl Person {
    pub fn id(self) -> u64 {
        self.0
    }
}

impl From<&User> for Person {
    fn from(user: &User) -> Self {
        Self(user.id)
    }
}

/// Who the nano works for in this run.
impl From<&Run> for Person {
    fn from(run: &Run) -> Self {
        Self(run.user_id)
    }
}

/// Whoever wrote it.
impl From<&CallLink> for Person {
    fn from(link: &CallLink) -> Self {
        Self(link.user_id)
    }
}

impl From<&QueuedMessage> for Person {
    fn from(message: &QueuedMessage) -> Self {
        Self(message.user_id)
    }
}

impl From<&SpaceMember> for Person {
    fn from(member: &SpaceMember) -> Self {
        Self(member.user_id)
    }
}

/// Who it works for, which is whoever its nano worked for when it started it.
impl From<&Subagent> for Person {
    fn from(subagent: &Subagent) -> Self {
        Self(subagent.user_id)
    }
}

/// Who the nano that asked works for, and so the one it asked too.
impl From<&Exchange> for Person {
    fn from(exchange: &Exchange) -> Self {
        Self(exchange.user_id)
    }
}

/// Whoever asked for it.
impl From<&Question> for Person {
    fn from(question: &Question) -> Self {
        Self(question.user_id)
    }
}

impl From<&Goal> for Person {
    fn from(goal: &Goal) -> Self {
        Self(goal.user_id)
    }
}

impl From<&Routine> for Person {
    fn from(routine: &Routine) -> Self {
        Self(routine.user_id)
    }
}

impl From<&Tidying> for Person {
    fn from(tidying: &Tidying) -> Self {
        Self(tidying.user_id)
    }
}

impl From<&McpServer> for Person {
    fn from(server: &McpServer) -> Self {
        Self(server.user_id)
    }
}

impl From<&ApprovalRule> for Person {
    fn from(rule: &ApprovalRule) -> Self {
        Self(rule.user_id)
    }
}

impl From<&UsageRecord> for Person {
    fn from(record: &UsageRecord) -> Self {
        Self(record.user_id)
    }
}

impl From<&ModelConnection> for Person {
    fn from(connection: &ModelConnection) -> Self {
        Self(connection.user_id)
    }
}

impl From<&PushSubscription> for Person {
    fn from(subscription: &PushSubscription) -> Self {
        Self(subscription.user_id)
    }
}

/// Whoever linked it. What they send from Telegram counts as theirs.
impl From<&TelegramAccount> for Person {
    fn from(account: &TelegramAccount) -> Self {
        Self(account.user_id)
    }
}

/// Whoever linked it. What they send from there counts as theirs.
impl From<&ChatAccount> for Person {
    fn from(account: &ChatAccount) -> Self {
        Self(account.user_id)
    }
}

/// Whoever linked it. What's proven to come from there counts as theirs.
impl From<&MailAccount> for Person {
    fn from(account: &MailAccount) -> Self {
        Self(account.user_id)
    }
}
