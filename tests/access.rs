//! Who gets in where. Every route is in the table below, so a new one can't be forgotten.

use std::collections::BTreeSet;

use app::actions::artifact_comments::{self, Said};
use app::actions::nanos::open_conversation;
use app::actions::tasks::Change;
use app::actions::{groups, invites, lists, members, readings, side_chats, spaces, tasks, voice};
use app::ai::nano_agent::NanoAgent;
use app::models::{
    ApprovalRule, Block, CallStatus, Can, ChatAccount, ChatApp, ChatKind, Choice, CodingSession, CodingWorkplace,
    Effect, FieldKind, Goal, GroupMessage, GuestLink, GuestRole, IncomingMail, MailAccount, McpServer, Meeting,
    MeetingService, MeetingStatus, Memory, ModelConnection, Nano, NanoPicture, OwnComputer, Page, PageGuest, PageKind,
    PagePicture, PageRevision, Passkey, Pause, PaymentCard, PhoneCall, Platform, Provider, PushSubscription, Question,
    QueuedMessage, Recording, RecordsPart, RecordsView, RegisteredApp, Room, Routine, RuleKind, Run, SavedLogin,
    Screenshot, SharedFile, Skill, SpaceInvite, SpaceMember, SsoAccount, SsoSetting, Subagent, TaskChange, TaskPart,
    TaskStatus, TelegramAccount, Tidying, Trigger, Upload, User, WaitingMail,
};
use app::services::calls::talk::Line;
use app::services::sandbox::{Sandbox, ScreenOf};
use app::testing::join;
use laravel::ai::Agent;
use laravel::db::Json;
use laravel::model::{create, update};
use laravel::storage;
use laravel::testing::TestResponse;
use laravel::testing::prelude::*;
use serde_json::Value;

#[derive(Clone, Copy, Debug, PartialEq)]
enum Who {
    /// Not about anyone's things: whoever isn't signed in may come too.
    Anyone,
    /// Someone's own page or their own new thing, so it names nobody else's.
    SignedIn,
    /// Everyone in the space. A routine they can only pause.
    Members,
    /// The space's owners.
    Owners,
    /// Whoever hired the nano or opened the chat, and the space's owners. The others know it's there.
    MakerOrOwners,
    /// Whoever set the install up.
    Installer,
    /// The one it belongs to, and nobody else in the space.
    Theirs,
    /// The one it belongs to. The others in the space may know it's there.
    TheirsInSight,
    /// The one it's about and the owners.
    TheirsOrOwners,
    /// People without an account who joined this artifact. Nobody else, not even its space's owners.
    Guests,
    /// Those of them who may use it, and not only look.
    Participants,
    /// Those of them who may also change what it is.
    Editors,
    /// Those of them who decide about the others too.
    Admins,
}
use Who::*;

const ROUTES: &[(&str, Who)] = &[
    ("GET /invite", Anyone),
    ("POST /invite", Anyone),
    ("GET /login", Anyone),
    ("POST /login", Anyone),
    ("POST /login/passkey/challenge", Anyone),
    ("POST /login/passkey", Anyone),
    ("POST /login/sso", Anyone),
    ("GET /login/sso/callback", Anyone),
    ("GET /register", Anyone),
    ("POST /register", Anyone),
    ("POST /invite/account", Anyone),
    ("GET /feed", Anyone),
    ("GET /api/calls/line", Anyone),
    // Whoever opens it shows who they are on the line itself...
    ("GET /api/own-computers/line", Anyone),
    ("POST /api/calls/incoming", Anyone),
    ("POST /api/calls/incoming/code", Anyone),
    ("POST /api/calls/answered", Anyone),
    ("POST /api/telnyx", Anyone),
    ("POST /logout", SignedIn),
    ("POST /invite/join", SignedIn),
    ("GET /", SignedIn),
    ("GET /welcome", SignedIn),
    ("GET /welcome/{step}", SignedIn),
    ("DELETE /welcome", SignedIn),
    ("POST /welcome/model-test", SignedIn),
    ("DELETE /setup", SignedIn),
    ("GET /share", SignedIn),
    ("GET /nanos/new", SignedIn),
    ("POST /nanos", SignedIn),
    ("GET /import", SignedIn),
    ("POST /import/preview", SignedIn),
    ("POST /import", SignedIn),
    ("GET /nanos/{nano}", Members),
    ("POST /nanos/{nano}/chats", Members),
    ("GET /chats/{side_chat}", Members),
    ("PATCH /chats/{side_chat}", Members),
    ("POST /chats/{side_chat}/messages", Members),
    ("POST /chats/{side_chat}/stop", Members),
    ("POST /chats/{side_chat}/queue", Members),
    ("POST /chats/{side_chat}/read", Members),
    ("POST /chats/{side_chat}/readings", Members),
    ("GET /chats/{side_chat}/watch", Members),
    ("DELETE /chats/{side_chat}", MakerOrOwners),
    ("PATCH /nanos/{nano}", Members),
    ("POST /nanos/{nano}/picture", Members),
    ("GET /nanos/{nano}/pictures/{picture}", Members),
    ("POST /nanos/{nano}/messages", Members),
    ("GET /nanos/{nano}/uploads/{upload}", Members),
    ("POST /nanos/{nano}/approvals", Members),
    ("POST /nanos/{nano}/logins", Members),
    ("POST /nanos/{nano}/payments", Members),
    ("POST /nanos/{nano}/stop", Members),
    ("POST /subagents/{subagent}/stop", TheirsInSight),
    ("POST /coding-sessions/{coding_session}/stop", TheirsInSight),
    ("POST /goals/{goal}/pause", Theirs),
    ("POST /goals/{goal}/resume", Theirs),
    ("DELETE /goals/{goal}", Theirs),
    ("POST /questions/{question}/answer", Theirs),
    ("DELETE /meetings/{meeting}", Theirs),
    ("POST /calls/{phone_call}/messages", Theirs),
    ("DELETE /calls/{phone_call}", Theirs),
    ("POST /nanos/{nano}/queue", Members),
    ("POST /groups/{group}/queue", Members),
    ("PATCH /queued-messages/{queued_message}", Theirs),
    ("DELETE /queued-messages/{queued_message}", Theirs),
    ("PUT /queued-messages/{queued_message}/place", Theirs),
    ("POST /queued-messages/{queued_message}/send", Theirs),
    ("PUT /nanos/{nano}/model", Members),
    ("PUT /nanos/{nano}/computer", Members),
    ("DELETE /nanos/{nano}/computer", Members),
    ("POST /nanos/{nano}/computer/files", Members),
    ("PUT /nanos/{nano}/tailnet", Members),
    ("DELETE /nanos/{nano}/tailnet", Members),
    ("GET /nanos/{nano}/files", Members),
    ("POST /nanos/{nano}/files", Members),
    ("DELETE /nanos/{nano}/files", Members),
    ("GET /nanos/{nano}/files/image", Members),
    ("GET /nanos/{nano}/files/video", Members),
    ("GET /nanos/{nano}/screenshots/{screenshot}", Members),
    ("GET /nanos/{nano}/recordings/{recording}", Members),
    ("GET /nanos/{nano}/given/{shared_file}", Members),
    ("GET /nanos/{nano}/screen", Members),
    ("GET /nanos/{nano}/terminal", Members),
    ("GET /nanos/{nano}/talk", Members),
    ("POST /nanos/{nano}/archive", Members),
    ("DELETE /nanos/{nano}/archive", Members),
    ("POST /nanos/{nano}/read", Members),
    ("POST /nanos/{nano}/pin", Members),
    ("DELETE /nanos/{nano}/pin", Members),
    ("PUT /nanos/{nano}/pin/place", Members),
    ("DELETE /nanos/{nano}", MakerOrOwners),
    ("GET /nanos/{nano}/export", MakerOrOwners),
    ("POST /nanos/{nano}/export", MakerOrOwners),
    ("POST /nanos/{nano}/memories", Members),
    ("PATCH /memories/{memory}", Members),
    ("DELETE /memories/{memory}", Members),
    ("POST /tidyings/{tidying}/restore", Members),
    ("POST /nanos/{nano}/routines", Members),
    ("PATCH /routines/{routine}", Members),
    ("POST /routines/{routine}/owner", Members),
    ("DELETE /routines/{routine}/run", Members),
    ("DELETE /routines/{routine}", Members),
    ("POST /routines/{routine}/run", TheirsInSight),
    ("POST /routines/{routine}/vouch", TheirsInSight),
    ("POST /routines/{routine}/webhook", TheirsInSight),
    ("DELETE /routines/{routine}/webhook", TheirsInSight),
    ("POST /routines/{routine}/github", TheirsInSight),
    ("DELETE /routines/{routine}/github", TheirsInSight),
    ("GET /groups/new", SignedIn),
    ("POST /groups", SignedIn),
    ("GET /groups/{group}", Members),
    ("PATCH /groups/{group}", Members),
    ("DELETE /groups/{group}", MakerOrOwners),
    ("POST /groups/{group}/messages", Members),
    ("GET /groups/{group}/files/{shared_file}", Members),
    ("POST /groups/{group}/stop", Members),
    ("POST /groups/{group}/read", Members),
    ("POST /groups/{group}/pin", Members),
    ("DELETE /groups/{group}/pin", Members),
    ("PUT /groups/{group}/pin/place", Members),
    ("GET /groups/{group}/watch", Members),
    ("GET /approvals", SignedIn),
    ("GET /search", SignedIn),
    ("GET /approvals/watch", SignedIn),
    ("POST /dictation", SignedIn),
    ("GET /pages/{page}", Members),
    ("GET /pages/{page}/app", Members),
    ("GET /pages/{page}/manifest", Members),
    ("POST /pages/{page}/pin", Members),
    ("DELETE /pages/{page}/pin", Members),
    ("PUT /pages/{page}/pin/place", Members),
    ("PATCH /pages/{page}", MakerOrOwners),
    ("DELETE /pages/{page}", MakerOrOwners),
    ("GET /pages/{page}/pictures/{picture}", Members),
    ("POST /pages/{page}/records", Members),
    ("PATCH /pages/{page}/records/{record}", Members),
    ("DELETE /pages/{page}/records/{record}", Members),
    // Clearing what's only theirs. Nobody can name another person there...
    ("DELETE /pages/{page}/data/mine", Members),
    ("PUT /pages/{page}/data", Members),
    // What went wrong for them. Nobody can name another person there either...
    ("POST /pages/{page}/problems", Members),
    ("DELETE /pages/{page}/problems", Members),
    ("POST /pages/{page}/messages", Members),
    ("POST /pages/{page}/comments", Members),
    ("POST /pages/{page}/comment-requests", Members),
    ("PATCH /artifact-comments/{artifact_comment}", Members),
    ("DELETE /artifact-comments/{artifact_comment}", MakerOrOwners),
    ("DELETE /pages/{page}/data", MakerOrOwners),
    ("GET /lists/{list}", Members),
    ("DELETE /lists/{list}", MakerOrOwners),
    ("GET /lists/{list}/export", Members),
    ("POST /lists/{list}/import", Members),
    ("POST /lists/{list}/records/{record}/restore", Members),
    ("POST /lists/{list}/deletions/{deletion}/restore", Members),
    ("DELETE /lists/{list}/imports/{import}", Members),
    ("GET /spaces/{space}/tasks", Members),
    ("POST /spaces/{space}/tasks", Members),
    ("PATCH /tasks/{task}", Members),
    ("DELETE /tasks/{task}", MakerOrOwners),
    ("POST /tasks/{task}/restore", Members),
    ("POST /tasks/{task}/comments", Members),
    ("DELETE /comments/{task_comment}", MakerOrOwners),
    ("DELETE /moves/{task_change}", Members),
    ("POST /pages/{page}/versions", MakerOrOwners),
    ("PUT /pages/{page}/sheet", MakerOrOwners),
    ("PUT /pages/{page}/link", MakerOrOwners),
    ("DELETE /pages/{page}/link", MakerOrOwners),
    ("POST /pages/{page}/guest-links", MakerOrOwners),
    ("DELETE /guest-links/{guest_link}", MakerOrOwners),
    ("PUT /pages/{page}/guest-limit", MakerOrOwners),
    ("PUT /pages/{page}/nanos/{other}", MakerOrOwners),
    ("PATCH /guests/{page_guest}", MakerOrOwners),
    ("DELETE /guests/{page_guest}", MakerOrOwners),
    ("GET /guests/{page_guest}/chat", Theirs),
    ("POST /guests/{page_guest}/chat", MakerOrOwners),
    ("DELETE /guests/{page_guest}/chat", Theirs),
    ("GET /guest/{page}/join", Anyone),
    ("POST /guest/{page}/join", Anyone),
    ("POST /guest/{page}", Anyone),
    ("GET /guest/{page}", Guests),
    ("GET /guest/{page}/app", Guests),
    ("GET /guest/{page}/manifest", Guests),
    ("DELETE /guest/{page}", Guests),
    ("GET /guest/{page}/pictures/{picture}", Guests),
    ("GET /guest/{page}/feed", Guests),
    ("PUT /guest/{page}/data", Participants),
    ("POST /guest/{page}/messages", Participants),
    ("DELETE /guest/{page}/messages", Participants),
    ("POST /guest/{page}/versions", Editors),
    ("PUT /guest/{page}/sheet", Editors),
    ("POST /guest/{page}/comments", Participants),
    ("PATCH /guest/{page}/comments/{comment}", Participants),
    ("DELETE /guest/{page}/comments/{comment}", Participants),
    ("POST /guest/{page}/comment-requests", Editors),
    ("POST /guest/{page}/links", Admins),
    ("DELETE /guest/{page}/links/{link}", Admins),
    ("PATCH /guest/{page}/guests/{guest}", Admins),
    ("DELETE /guest/{page}/guests/{guest}", Admins),
    ("DELETE /guest/{page}/artifact", Admins),
    ("GET /p/frame", Anyone),
    ("GET /app-icons/{colour}/{sign}/{size}", Anyone),
    ("GET /p/{key}", Anyone),
    ("GET /p/{key}/pictures/{picture}", Anyone),
    ("GET /settings", SignedIn),
    ("GET /settings/general", SignedIn),
    ("GET /settings/appearance", SignedIn),
    ("GET /settings/memory", SignedIn),
    ("GET /settings/space", SignedIn),
    // It's always the caller's own...
    ("GET /settings/my-computers", SignedIn),
    ("POST /settings/my-computers/codes", SignedIn),
    ("PUT /settings/my-computers/{own_computer}", Theirs),
    ("DELETE /settings/my-computers/{own_computer}", Theirs),
    ("GET /settings/coding", SignedIn),
    ("DELETE /settings/coding", SignedIn),
    ("GET /settings/coding/terminal", SignedIn),
    ("POST /settings/coding/workplaces", SignedIn),
    ("PUT /settings/coding/workplaces/{coding_workplace}", Theirs),
    ("DELETE /settings/coding/workplaces/{coding_workplace}", Theirs),
    ("GET /settings/keychain", SignedIn),
    ("POST /settings/keychain", SignedIn),
    ("PUT /settings/keychain/{saved_login}", Theirs),
    ("DELETE /settings/keychain/{saved_login}", Theirs),
    ("POST /settings/payment-cards", SignedIn),
    ("PUT /settings/payment-cards/{payment_card}", Theirs),
    ("DELETE /settings/payment-cards/{payment_card}", Theirs),
    ("GET /settings/skills", SignedIn),
    ("POST /settings/skills", SignedIn),
    ("GET /settings/skills/new", SignedIn),
    ("GET /settings/skills/github", SignedIn),
    ("POST /settings/skills/github", SignedIn),
    ("GET /settings/skills/starters/{name}", SignedIn),
    ("POST /settings/skills/starters/{name}", SignedIn),
    ("GET /settings/skills/{skill}", Theirs),
    ("PUT /settings/skills/{skill}", Theirs),
    ("PATCH /settings/skills/{skill}", Theirs),
    ("DELETE /settings/skills/{skill}", Theirs),
    ("POST /settings/skills/{skill}/vouch", Theirs),
    ("GET /settings/skills/{skill}/update", Theirs),
    ("PUT /settings/skills/{skill}/update", Theirs),
    ("GET /settings/computers", Installer),
    ("PUT /settings/computers", Installer),
    ("PUT /settings/computers/{place}/key", Installer),
    ("DELETE /settings/computers/{place}/key", Installer),
    ("POST /settings/computers/{place}/test", Installer),
    ("DELETE /settings/computers/{place}", Installer),
    ("POST /settings/computers/{place}/files", Installer),
    ("GET /settings/backups", Installer),
    ("PUT /settings/backups", Installer),
    ("POST /settings/backups", Installer),
    ("DELETE /settings/backups/{backup}", Installer),
    ("POST /settings/backups/{backup}/download", Installer),
    ("GET /settings/backups/{backup}/download", Installer),
    ("GET /settings/privacy", SignedIn),
    ("PUT /settings/artifacts", Installer),
    ("POST /settings/privacy/notice", Installer),
    ("DELETE /settings/privacy/notice", Installer),
    ("GET /settings/search", SignedIn),
    ("PUT /settings/search", Installer),
    ("DELETE /settings/search/key", Installer),
    ("GET /settings/calls", SignedIn),
    ("PUT /settings/calls", Installer),
    ("DELETE /settings/calls", Installer),
    ("POST /settings/calls/phone", SignedIn),
    ("PATCH /settings/calls/phone", SignedIn),
    ("DELETE /settings/calls/phone", SignedIn),
    ("GET /settings/history", SignedIn),
    ("GET /settings/history/tools", SignedIn),
    ("POST /settings/history", SignedIn),
    ("PATCH /settings/history", SignedIn),
    ("DELETE /settings/history", SignedIn),
    ("GET /settings/meetings", SignedIn),
    ("PUT /settings/meetings", Installer),
    ("DELETE /settings/meetings", Installer),
    ("GET /settings/usage", SignedIn),
    ("PUT /settings/spending-limit", SignedIn),
    ("POST /settings/pause", SignedIn),
    ("DELETE /settings/pause", SignedIn),
    ("GET /settings/models", SignedIn),
    ("POST /settings/models", SignedIn),
    ("GET /settings/chatgpt/sign-in", SignedIn),
    ("POST /settings/chatgpt/sign-in", SignedIn),
    ("PUT /settings/main-model", SignedIn),
    ("PUT /settings/backup-model", SignedIn),
    ("PUT /settings/picture-model", SignedIn),
    ("PUT /settings/special-models/{specialty}", SignedIn),
    ("PUT /settings/effort", SignedIn),
    ("PUT /settings/summaries", SignedIn),
    ("GET /settings/timezone", SignedIn),
    ("PUT /settings/timezone", SignedIn),
    ("GET /settings/approvals", SignedIn),
    ("PUT /settings/approvals", SignedIn),
    ("PUT /settings/approval-model", SignedIn),
    ("POST /settings/approval-rules", SignedIn),
    ("GET /settings/connections", SignedIn),
    ("POST /settings/connections", SignedIn),
    ("GET /settings/connections/apis/new", SignedIn),
    ("POST /settings/connections/apis/preview", SignedIn),
    ("POST /settings/connections/apis", SignedIn),
    ("POST /settings/registered-apps", SignedIn),
    ("PUT /settings/registered-apps/{registered_app}", Theirs),
    ("POST /settings/registered-apps/{registered_app}/share", Installer),
    ("DELETE /settings/registered-apps/{registered_app}", Theirs),
    ("PUT /settings/composio", Installer),
    ("DELETE /settings/composio", Installer),
    ("POST /settings/composio/apps", SignedIn),
    ("GET /settings/composio/callback", SignedIn),
    ("GET /nanos/{nano}/watch", Members),
    ("GET /settings/voice", SignedIn),
    ("PATCH /settings/voice", SignedIn),
    ("PUT /settings/voice/model", SignedIn),
    ("PUT /settings/voice/speaker", SignedIn),
    ("PUT /settings/voice/live", SignedIn),
    ("POST /settings/voice/sample", SignedIn),
    ("POST /nanos/{nano}/readings", Members),
    ("POST /groups/{group}/readings", Members),
    ("GET /readings/{reading}/{piece}", Theirs),
    ("DELETE /readings/{reading}", SignedIn),
    ("GET /settings/messaging", SignedIn),
    ("POST /settings/messaging/code", SignedIn),
    ("PATCH /settings/messaging/account", Theirs),
    ("DELETE /settings/messaging/account", Theirs),
    ("PUT /settings/messaging/bot", Installer),
    ("DELETE /settings/messaging/bot", Installer),
    ("PUT /settings/messaging/apps/slack", Installer),
    ("PATCH /settings/messaging/apps/slack", Installer),
    ("PUT /settings/messaging/apps/whatsapp", Installer),
    ("PUT /settings/messaging/apps/teams", Installer),
    ("PUT /settings/messaging/apps/lark", Installer),
    ("GET /settings/messaging/apps/teams/package", Installer),
    ("PUT /settings/messaging/apps/sms", Installer),
    ("DELETE /settings/messaging/apps/{chat_app}", Installer),
    ("POST /settings/messaging/apps/{chat_app}/code", SignedIn),
    ("PATCH /settings/messaging/apps/{chat_app}/account", Theirs),
    ("DELETE /settings/messaging/apps/{chat_app}/account", Theirs),
    ("PUT /settings/messaging/mailbox", Installer),
    ("DELETE /settings/messaging/mailbox", Installer),
    ("PUT /settings/messaging/mailbox/writing", Installer),
    ("POST /settings/messaging/address/code", SignedIn),
    ("POST /settings/messaging/address", SignedIn),
    ("PATCH /settings/messaging/address", Theirs),
    ("DELETE /settings/messaging/address", Theirs),
    ("DELETE /settings/messaging/address/notes", Theirs),
    ("POST /settings/messaging/mails/{waiting_mail}", Theirs),
    ("DELETE /settings/messaging/mails/{waiting_mail}", Theirs),
    ("GET /settings/login", SignedIn),
    ("POST /payments/confirm", SignedIn),
    ("POST /payments/confirm/passkey", SignedIn),
    ("POST /payments/confirm/passkey/challenge", SignedIn),
    ("POST /payments/confirm/sso", SignedIn),
    ("POST /settings/login/confirm", SignedIn),
    ("POST /settings/login/confirm/passkey", SignedIn),
    ("POST /settings/login/confirm/passkey/challenge", SignedIn),
    ("PUT /settings/login/password", SignedIn),
    ("DELETE /settings/login/devices", SignedIn),
    ("POST /settings/login/confirm/sso", SignedIn),
    ("POST /settings/login/sso", SignedIn),
    ("DELETE /settings/login/sso", SignedIn),
    ("GET /settings/sso", Installer),
    ("PUT /settings/sso", Installer),
    ("DELETE /settings/sso", Installer),
    ("DELETE /settings/sso/accounts/{sso_account}", Installer),
    ("POST /settings/sso/required", Installer),
    ("DELETE /settings/sso/required", Installer),
    ("POST /settings/passkeys", SignedIn),
    ("POST /settings/passkeys/challenge", SignedIn),
    ("PATCH /settings/passkeys/{passkey}", Theirs),
    ("DELETE /settings/passkeys/{passkey}", Theirs),
    ("PUT /settings/learning", SignedIn),
    ("PUT /settings/tidying", SignedIn),
    ("GET /settings/notifications", SignedIn),
    ("PUT /settings/notifications", SignedIn),
    ("POST /settings/notifications/devices", SignedIn),
    ("DELETE /settings/notifications/devices/{push_subscription}", Theirs),
    ("POST /api/telegram", Anyone),
    ("GET /api/whatsapp", Anyone),
    ("POST /api/whatsapp", Anyone),
    ("POST /api/teams", Anyone),
    ("POST /spaces", SignedIn),
    ("POST /spaces/{space}/memories", Members),
    ("POST /spaces/{space}/open", Members),
    ("PATCH /spaces/{space}", Owners),
    ("POST /spaces/{space}/invites", Owners),
    ("DELETE /spaces/{space}", Owners),
    ("DELETE /invites/{space_invite}", Owners),
    ("PUT /members/{space_member}/owner", Owners),
    ("DELETE /members/{space_member}", TheirsOrOwners),
    ("PUT /settings/models/{model_connection}", Theirs),
    ("POST /settings/models/{model_connection}/test", Theirs),
    ("DELETE /settings/models/{model_connection}", Theirs),
    ("PATCH /settings/approval-rules/{approval_rule}", Theirs),
    ("DELETE /settings/approval-rules/{approval_rule}", Theirs),
    ("GET /settings/connections/{mcp_server}", Theirs),
    ("PATCH /settings/connections/{mcp_server}", Theirs),
    ("PUT /settings/connections/{mcp_server}/tools", Theirs),
    ("POST /settings/connections/{mcp_server}/sign-in", Theirs),
    ("POST /settings/connections/{mcp_server}/check", Theirs),
    ("DELETE /settings/connections/{mcp_server}", Theirs),
    ("POST /api/webhooks/{webhook}", Anyone),
    ("POST /api/github/{github}", Anyone),
    ("GET /oauth/client.json", Anyone),
    ("GET /auth/callback", Anyone),
    ("GET /settings/connections/callback", SignedIn),
    ("GET /{fallback}", Anyone),
    ("GET /api/{fallback}", Anyone),
    // The framework's own...
    ("GET /_workflow/resume", Anyone),
    ("POST /_workflow/resume", Anyone),
];

#[derive(Clone, Copy, Debug, PartialEq)]
enum Visitor {
    /// Isn't signed in.
    Stranger,
    /// Isn't signed in either, and joined the artifact as a guest who can only look.
    Viewer,
    /// The same, and may use it.
    Participant,
    /// The same, and may also have it changed.
    Editor,
    /// The same, and may also decide about the other guests.
    Admin,
    Outsider,
    /// Was in the space, and was removed.
    Former,
    Member,
    /// The member whose routine, keys and membership the requests are about.
    Holder,
    Owner,
}

impl Visitor {
    /// What they may do as a guest, if they are one.
    fn role(self) -> Option<GuestRole> {
        match self {
            Self::Viewer => Some(GuestRole::Viewer),
            Self::Participant => Some(GuestRole::Participant),
            Self::Editor => Some(GuestRole::Editor),
            Self::Admin => Some(GuestRole::Admin),
            _ => None,
        }
    }

    fn has_account(self) -> bool {
        self != Self::Stranger && self.role().is_none()
    }
}

const VISITORS: [Visitor; 10] = [
    Visitor::Stranger,
    Visitor::Viewer,
    Visitor::Participant,
    Visitor::Editor,
    Visitor::Admin,
    Visitor::Outsider,
    Visitor::Former,
    Visitor::Member,
    Visitor::Holder,
    Visitor::Owner,
];

/// Where nothing answers, so no test talks to anyone.
const NOWHERE: &str = "http://127.0.0.1:9";

/// What someone sent along with a message.
const FILE: &str = "uploads/1/a";
const VIDEO: &str = "uploads/1/video";

/// How the key of a picture on a page starts.
const PICTURE: &str = "a-picture-";

/// One space with one of everything.
struct World {
    outsider: User,
    former: User,
    member: User,
    holder: User,
    owner: User,
    picture: String,
    /// What someone has read to them.
    reading: String,
    /// A file that the nano gave in its own chat.
    given: u64,
    /// What each guest said about the artifact, if they could.
    remarks: Vec<(GuestRole, u64)>,
    ids: Vec<(&'static str, u64)>,
}

impl World {
    async fn new() -> laravel::Result<Self> {
        let owner = User::factory().create().await?;
        let outsider = User::factory().create().await?;
        let [former, member, holder] = [
            User::factory().create().await?,
            User::factory().create().await?,
            User::factory().create().await?,
        ];
        let space = spaces::create("The house", &owner).await?;
        let (space_id, holder_id) = (space.id, holder.id);

        for person in [&former, &member, &holder] {
            join(person, space.id).await?;
        }

        let nano = Nano::factory()
            .state(move |made, _| made.creator_id(holder_id).space_id(space_id))
            .create()
            .await?;
        open_conversation(&nano).await?;
        let nano_id = nano.id;
        let other = Nano::factory()
            .state(move |made, _| made.creator_id(holder_id).space_id(space_id))
            .create()
            .await?;
        let group = groups::start(space.id, &holder, "Launch", &[nano.id, other.id])
            .await?
            .expect("a group");
        let side_chat = side_chats::open(&nano, &holder).await?;
        let run = create!(Run {
            room: Room::MAIN,
            nano_id: nano.id,
            user_id: holder.id,
            prompt: "Hi",
            prompt_saved: true,
            attempts: 1,
            trigger: Trigger::Message,
            status: app::models::RunStatus::Completed,
        })
        .await?;
        let subagent = create!(Subagent {
            room: Room::MAIN,
            nano_id: nano.id,
            user_id: holder.id,
            conversation_id: laravel::str::uuid7().to_string(),
            name: "Research",
            task: "Compare the prices",
        })
        .await?;
        let coding = create!(CodingSession {
            user_id: holder.id,
            nano_id: Some(nano.id),
            what: "the cart",
            session: laravel::str::uuid7().to_string(),
            repository: "mara/shop",
            workplace: "Shop",
            mark: 1_u64,
            chain: "chain",
            asked_in: run.id,
            turns: 1_u32,
            began_at: laravel::now().timestamp(),
        })
        .await?;
        let upload = create!(Upload {
            nano: &nano,
            run: &run,
            name: "a.txt",
            media_type: "text/plain",
            size: 2_u64,
            path: FILE,
        })
        .await?;
        let meeting = create!(Meeting {
            nano_id: nano.id,
            user_id: holder.id,
            service: MeetingService::Vexa,
            address: "private address",
            platform: Platform::Zoom,
            code: "private code",
            purpose: "Private purpose",
            status: MeetingStatus::Listening,
        })
        .await?;
        let call = create!(PhoneCall {
            nano_id: nano.id,
            user_id: holder.id,
            account: "private account",
            token_hash: "private hash",
            number: "+4930123456",
            who: "Private person",
            goal: "Private goal",
            facts: Json(Vec::<String>::new()),
            most_seconds: 600_u32,
            status: CallStatus::Talking,
            said: Json(Vec::<Line>::new()),
        })
        .await?;
        let goal = create!(Goal {
            nano_id: nano.id,
            user_id: holder.id,
            text: "Find a cheaper host",
            told_at: laravel::now(),
        })
        .await?;
        let question = create!(Question {
            room: Room::MAIN,
            nano_id: nano.id,
            user_id: holder.id,
            run_id: run.id,
            text: "Private question",
            options: Json(vec![
                Choice {
                    label: "Yes".to_owned(),
                    about: None,
                },
                Choice {
                    label: "No".to_owned(),
                    about: None,
                },
            ]),
        })
        .await?;
        let queued = create!(QueuedMessage {
            nano_id: Some(nano.id),
            user_id: holder.id,
            text: "Private plans",
            files: Vec::new(),
            mentions: Vec::<u64>::new(),
            position: 0_u32,
            paused: Some(Pause::Stopped),
        })
        .await?;
        let given = create!(GroupMessage {
            group_id: group.id,
            nano_id: Some(nano.id),
            author: Some(nano.name.clone()),
            text: "Here",
            recipients: Vec::<u64>::new(),
        })
        .await?;
        let shared_file = create!(SharedFile {
            group_message_id: Some(given.id),
            source: "/workspace/a.txt",
            folder: "shared/Pip-1",
            name: "a.txt",
            media_type: "text/plain",
            size: 2_u64,
            path: FILE,
        })
        .await?;
        let given_file = create!(SharedFile {
            run_id: Some(run.id),
            source: "/workspace/a.txt",
            folder: "",
            name: "a.txt",
            media_type: "text/plain",
            size: 2_u64,
            path: FILE,
        })
        .await?;
        let screenshot = create!(Screenshot {
            nano_id: nano.id,
            address: "https://news.example.com",
            image: vec![1_u8],
        })
        .await?;
        // A computer that's reset takes the file of its videos along...
        storage::disk("local")?.put(VIDEO, "Hi").await?;
        let recording = create!(Recording {
            nano_id: nano.id,
            screen: ScreenOf::Browser,
            seconds: 2_u64,
            size: 2_u64,
            path: VIDEO,
        })
        .await?;
        let list = lists::make(
            space.id,
            &holder,
            "Expenses",
            vec![lists::NewField {
                name: "What".to_owned(),
                kind: FieldKind::Text,
                choices: Vec::new(),
                currency: None,
                list: None,
            }],
        )
        .await?
        .expect("a list");
        let entry = lists::Entry {
            seen: None,
            values: [("f1".to_owned(), "Private tea".to_owned())].into(),
        };
        let records = lists::save(&list, &holder, vec![entry]).await?.expect("a record");
        let mut page = create!(Page {
            nano: &nano,
            title: "Sales",
            revision: 1,
            preview: Json(Vec::new()),
            saved_at: laravel::now().timestamp(),
        })
        .await?;
        create!(PageRevision {
            page_id: page.id,
            number: 1,
            blocks: Json(vec![Block::Records {
                title: None,
                part: RecordsPart {
                    list: list.id,
                    fields: vec!["f1".to_owned()],
                    can: vec![Can::Add, Can::Change, Can::Delete],
                    view: RecordsView::Table,
                    group_by: None,
                    sort_by: None,
                    descending: None,
                },
            }]),
            pictures: Json(vec![format!("{PICTURE}{}", page.id)]),
        })
        .await?;
        create!(PagePicture {
            page_id: page.id,
            key: format!("{PICTURE}{}", page.id),
            digest: "digest",
            media_type: "image/png",
            width: 1,
            height: 1,
            image: vec![1_u8],
        })
        .await?;
        let guest_link = create!(GuestLink {
            page_id: page.id,
            invited_by: holder.id,
            role: GuestRole::Viewer,
            token_hash: invites::hash(format!("link {}", page.id)),
        })
        .await?;
        let mut viewer = guest(&page, GuestRole::Viewer).await?;
        update!(viewer {
            invited_by: Some(holder.id)
        })
        .await?;
        // They only ever see what's said from then on...
        update!(page {
            comments_since: Some(0)
        })
        .await?;
        let mut remarks = Vec::new();

        for role in [GuestRole::Participant, GuestRole::Editor, GuestRole::Admin] {
            let mut writer = guest(&page, role).await?;
            // Or an admin could let nobody write...
            update!(writer {
                invited_by: Some(holder.id)
            })
            .await?;
            let said = Said {
                text: "A remark for guests",
                revision: 1,
                ..Said::default()
            };
            let remark = artifact_comments::add(&page, &writer, said).await?.expect("a comment");
            remarks.push((role, remark.id));
        }
        let task = tasks::add(space.id, &holder, "Private task", TaskStatus::Todo, None, None)
            .await?
            .expect("a task");
        let comment = tasks::comment(&task, &holder, "Hi", None).await?.expect("a comment");
        let remark = artifact_comments::add(
            &page,
            &holder,
            Said {
                text: "A remark for everyone in the space",
                revision: 1,
                ..Said::default()
            },
        )
        .await?
        .expect("a comment");
        let moved = tasks::change(
            &task,
            &holder,
            1,
            Change {
                status: Some(TaskStatus::Doing),
                ..Change::default()
            },
        )
        .await?
        .expect("a move");
        let moved = TaskChange::query()
            .filter(TaskChange::task_id.eq(moved.id))
            .filter(TaskChange::part.eq(TaskPart::Status))
            .first_or_fail()
            .await?;
        create!(NanoPicture {
            nano_id: nano.id,
            key: format!("{PICTURE}{}", page.id),
            media_type: "image/png",
            image: vec![1_u8],
        })
        .await?;
        let memory = create!(Memory {
            space_id: space.id,
            nano_id: Some(nano.id),
            writer_id: holder.id,
            by_owner: true,
            text: "Likes tea.",
        })
        .await?;
        let tidying = create!(Tidying {
            nano_id: nano.id,
            user_id: holder.id,
            unchecked: false,
            began_at: laravel::now(),
            changes: Json(Vec::new()),
        })
        .await?;
        let routine = Routine::factory()
            .state(move |made, _| made.user_id(holder_id).nano_id(nano_id))
            .create()
            .await?;
        let connection = ModelConnection::factory()
            .state(move |made, _| made.user_id(holder_id).provider(Provider::Compatible))
            .create()
            .await?;
        let login = app::testing::login();
        voice::pick_speaker(&holder, &login, Some((&connection, "private-voice".to_owned()))).await?;
        let Ok(readings::Started::Model { id: reading, .. }) = readings::sample(&holder, &login, None, None).await?
        else {
            panic!("nothing to hear");
        };
        let server = McpServer::factory()
            .state(move |made, _| made.user_id(holder_id).name("Private notes").address(NOWHERE))
            .create()
            .await?;
        let skill = Skill::factory()
            .state(move |made, _| {
                made.user_id(holder_id)
                    .steps("Private steps")
                    .repository(Some("ann/skills".to_owned()))
                    .folder(Some(String::new()))
                    .revision(Some("1".repeat(40)))
            })
            .create()
            .await?;
        let saved_login = create!(SavedLogin {
            user_id: holder.id,
            site: "https://private-site.test",
            username: "Private username",
            encrypted_password: laravel::crypt::encrypt_string("Private password")?,
            all_nanos: true,
            asks: true,
        })
        .await?;
        let payment_card = create!(PaymentCard {
            user_id: holder.id,
            name: "Private card",
            brand: "Visa",
            last_four: "4242",
            encrypted_details: laravel::crypt::encrypt_string(
                r#"{"number":"4242424242424242","month":4,"year":2099,"holder":"Ada"}"#
            )?,
            all_nanos: true,
        })
        .await?;
        let workplace = create!(CodingWorkplace {
            user_id: holder.id,
            name: "Private workplace",
            repository: "private/repository",
            note: "",
            all_nanos: true,
            asks: true,
        })
        .await?;
        let own_computer = create!(OwnComputer {
            user_id: holder.id,
            name: "Private computer",
            public_key: format!("key-{}", holder.id),
            system: "macOS",
            runs_as: "holder",
            version: "0.1.0",
            asks: true,
            all_nanos: true,
        })
        .await?;
        let rule = create!(ApprovalRule {
            user_id: holder.id,
            kind: RuleKind::Tool,
            value: "run_command",
            effect: Effect::Ask,
        })
        .await?;
        let registered = create!(RegisteredApp {
            registrar: "google",
            user_id: Some(holder.id),
            client_id: "private client",
            encrypted_secret: "",
        })
        .await?;
        let device = create!(PushSubscription {
            user_id: holder.id,
            endpoint: format!("https://push.example.com/{}", holder.id),
            public_key: "a-key",
            encrypted_auth: "",
            device: "Private laptop",
        })
        .await?;
        let passkey = create!(Passkey {
            user_id: holder.id,
            name: "Private key ring",
            site: "localhost",
            credential_id: format!("credential-{}", holder.id),
            user_handle: "handle",
            public_key: "key",
            transports: Json(vec![]),
            can_be_synced: false,
        })
        .await?;
        create!(SsoSetting {
            name: "Example",
            issuer: NOWHERE,
            client_id: "private client",
            encrypted_secret: None,
            domains: Json(vec!["private.example.com".to_owned()]),
        })
        .await?;
        let sso_account = create!(SsoAccount {
            user_id: holder.id,
            issuer: NOWHERE,
            subject: format!("private subject {}", holder.id),
            email: None,
            last_used_at: laravel::now(),
        })
        .await?;
        create!(ChatAccount {
            kind: ChatKind::Slack,
            user_id: holder.id,
            sender: format!("U{}", holder.id),
            chat: format!("D{}", holder.id),
            name: "Theirs",
            nano_id: None::<u64>,
            notices: true,
            read_up_to: "",
        })
        .await?;
        create!(TelegramAccount {
            user_id: holder.id,
            telegram_id: i64::try_from(holder.id)?,
            name: "@private",
            nano_id: Some(nano.id),
            notices: true,
        })
        .await?;
        let mail_account = create!(MailAccount {
            user_id: holder.id,
            address: format!("private-mail@{}.example.com", holder.id),
            nano_id: Some(nano.id),
        })
        .await?;
        let mail = create!(IncomingMail {
            mail_account_id: Some(mail_account.id),
            number: 1,
            handled: true,
        })
        .await?;
        let waiting = create!(WaitingMail {
            mail_account_id: mail_account.id,
            mail_id: mail.id,
            nano_ids: Json(vec![nano.id]),
            sent_at: laravel::now().timestamp(),
            text: "Private words",
        })
        .await?;
        invites::invite(&space, &app::testing::login(), &owner, None).await?;
        let invite = SpaceInvite::query()
            .filter(SpaceInvite::space_id.eq(space.id))
            .first_or_fail()
            .await?;
        let membership = async |user: &User| {
            SpaceMember::query()
                .filter(SpaceMember::space_id.eq(space.id))
                .filter(SpaceMember::user_id.eq(user.id))
                .first_or_fail()
                .await
        };
        let held = membership(&holder).await?;
        assert!(members::remove(&membership(&former).await?, &owner).await?);

        Ok(Self {
            outsider,
            former,
            member,
            holder,
            owner,
            picture: format!("{PICTURE}{}", page.id),
            reading,
            given: given_file.id,
            remarks,
            ids: vec![
                ("{nano}", nano.id),
                ("{group}", group.id),
                ("{side_chat}", side_chat.id),
                ("{goal}", goal.id),
                ("{question}", question.id),
                ("{meeting}", meeting.id),
                ("{phone_call}", call.id),
                ("{queued_message}", queued.id),
                ("{shared_file}", shared_file.id),
                ("{subagent}", subagent.id),
                ("{coding_session}", coding.id),
                ("{upload}", upload.id),
                ("{screenshot}", screenshot.id),
                ("{recording}", recording.id),
                ("{page}", page.id),
                ("{guest_link}", guest_link.id),
                ("{page_guest}", viewer.id),
                ("{link}", guest_link.id),
                ("{guest}", viewer.id),
                ("{other}", other.id),
                ("{list}", list.id),
                ("{record}", records[0].id),
                ("{task}", task.id),
                ("{task_comment}", comment.id),
                ("{artifact_comment}", remark.id),
                ("{task_change}", moved.id),
                ("{memory}", memory.id),
                ("{tidying}", tidying.id),
                ("{routine}", routine.id),
                ("{model_connection}", connection.id),
                ("{mcp_server}", server.id),
                ("{skill}", skill.id),
                ("{saved_login}", saved_login.id),
                ("{payment_card}", payment_card.id),
                ("{coding_workplace}", workplace.id),
                ("{own_computer}", own_computer.id),
                ("{approval_rule}", rule.id),
                ("{registered_app}", registered.id),
                ("{push_subscription}", device.id),
                ("{waiting_mail}", waiting.id),
                ("{passkey}", passkey.id),
                ("{sso_account}", sso_account.id),
                ("{space_invite}", invite.id),
                ("{space_member}", held.id),
                ("{space}", space.id),
            ],
        })
    }

    async fn visit(&self, app: &Application, route: &str, visitor: Visitor) -> TestResponse {
        let person = match visitor {
            Visitor::Stranger | Visitor::Viewer | Visitor::Participant | Visitor::Editor | Visitor::Admin => None,
            Visitor::Outsider => Some(&self.outsider),
            Visitor::Former => Some(&self.former),
            Visitor::Member => Some(&self.member),
            Visitor::Holder => Some(&self.holder),
            Visitor::Owner => Some(&self.owner),
        };

        self.ask(app, route, person, visitor.role()).await
    }

    async fn ask(
        &self,
        app: &Application,
        route: &str,
        person: Option<&User>,
        guest: Option<GuestRole>,
    ) -> TestResponse {
        let (method, path) = route.split_once(' ').expect("a method and a path");
        let path = path.replace("given/{shared_file}", &format!("given/{}", self.given));
        // Each of them only takes away their own...
        let own = self.remarks.iter().find(|(role, _)| Some(*role) == guest);
        let path = path.replace("{comment}", &own.unwrap_or(&self.remarks[0]).1.to_string());
        let path = self
            .ids
            .iter()
            .fold(path, |path, (name, id)| path.replace(name, &id.to_string()))
            .replace("{picture}", &self.picture)
            .replace("{reading}/{piece}", &format!("{}/0", self.reading))
            .replace("{reading}", &self.reading)
            .replace("{place}", "railway")
            .replace("{specialty}", "review")
            .replace("{step}", "apps")
            .replace("{chat_app}", "slack")
            .replace("{backup}", "nanocrew-0.3.0-20261230-030000.tar")
            .replace("starters/{name}", "starters/weekly-report");
        let path = if path.contains("/files") {
            path + "?path=a.txt"
        } else {
            path
        };
        let request = match method {
            "GET" => app.get(&path),
            "POST" => app.post(&path),
            "PUT" => app.put(&path),
            "PATCH" => app.patch(&path),
            _ => app.delete(&path),
        };
        let request = match person {
            Some(person) => request.acting_as(person),
            None => request,
        };
        let page = self.ids.iter().find(|(name, _)| *name == "{page}").expect("a page").1;
        let request = match guest {
            Some(role) => request.cookie("guest", token(page, role)),
            None => request,
        };

        match route {
            // Only our own pages may open one. This still isn't a WebSocket, so it ends there...
            "GET /nanos/{nano}/screen"
            | "GET /nanos/{nano}/terminal"
            | "GET /nanos/{nano}/talk"
            | "GET /settings/coding/terminal" => request.header("Origin", &laravel::config().app.url).await,
            "PATCH /routines/{routine}" => request.json(json!({ "active": false })).await,
            _ if path.ends_with("/records") || path.contains("/records/") => {
                let record = json!({ "revision": 1, "block": 0, "version": 1, "values": { "f1": "Oats" } });

                request.json(record).await
            }
            "PATCH /guests/{page_guest}" => request.json(json!({ "role": "viewer" })).await,
            "PUT /guest/{page}/data" => {
                let change = json!({ "key": "votes", "value": "1" });

                request.json(json!({ "scope": "mine", "changes": [change] })).await
            }
            "PUT /pages/{page}/nanos/{other}" | "POST /guest/{page}/links" | "PATCH /guest/{page}/guests/{guest}" => {
                request.json(json!({ "role": "participant" })).await
            }
            "POST /guest/{page}/comments" => request.json(json!({ "text": "Hi" })).await,
            "PATCH /guest/{page}/comments/{comment}" => request.json(json!({ "done": true })).await,
            "PUT /pages/{page}/guest-limit" => request.json(json!({ "messages_a_day": 5 })).await,
            "POST /guest/{page}/messages" => request.json(json!({ "text": "Hi" })).await,
            "POST /guest/{page}/versions" => request.json(json!({ "revision": 1 })).await,
            "PUT /guest/{page}/sheet" => {
                // The one they share is HTML, which has no cells...
                Page::query()
                    .filter(Page::id.eq(page))
                    .update()
                    .kind(PageKind::Sheet)
                    .await
                    .expect("a sheet");

                request.json(json!({ "revision": 1, "source": "a,b" })).await
            }
            _ if path.starts_with("/tasks/") => request.json(json!({ "version": 1 })).await,
            _ if method == "GET" => request.await,
            _ => request.json(json!({})).await,
        }
    }
}

/// What the browser of a guest holds.
fn token(page_id: u64, role: GuestRole) -> String {
    format!("{role:?} of {page_id}")
}

async fn guest(page: &Page, role: GuestRole) -> laravel::Result<PageGuest> {
    create!(PageGuest {
        page_id: page.id,
        name: "Mia",
        role: role,
        token_hash: invites::hash(token(page.id, role)),
        last_seen_at: laravel::now(),
    })
    .await
}

/// Whether a route lets a visitor in, and if not, whether it may say what's there.
fn may(who: Who, visitor: Visitor) -> bool {
    match (who, visitor) {
        (Anyone, _) => true,
        (Guests, visitor) => visitor.role().is_some(),
        (Participants, visitor) => visitor.role() >= Some(GuestRole::Participant),
        (Editors, visitor) => visitor.role() >= Some(GuestRole::Editor),
        (Admins, visitor) => visitor.role() == Some(GuestRole::Admin),
        (_, visitor) if !visitor.has_account() => false,
        (SignedIn, _) => true,
        (_, Visitor::Outsider | Visitor::Former) => false,
        (Members, _) => true,
        (Installer, _) => false,
        (Owners, visitor) => visitor == Visitor::Owner,
        (Theirs | TheirsInSight, visitor) => visitor == Visitor::Holder,
        (TheirsOrOwners | MakerOrOwners, visitor) => visitor != Visitor::Member,
    }
}

#[laravel::test]
async fn every_route_says_who_it_is_for(app: Application) {
    let list = app.command("route:list --json").await;
    let list: Vec<Value> = serde_json::from_str(list.output()).expect("the routes");
    let routes: BTreeSet<String> = list
        .iter()
        .flat_map(|route| {
            let methods = route["methods"].as_array().expect("methods");
            let uri = route["uri"].as_str().expect("an address").to_owned();

            methods
                .iter()
                .filter(|method| *method != "HEAD")
                .map(move |method| format!("{} {uri}", method.as_str().expect("a method")))
        })
        .collect();
    let table: BTreeSet<String> = ROUTES.iter().map(|(route, _)| (*route).to_owned()).collect();

    assert_eq!(routes, table);
}

/// Every route takes a few worlds, and one after the other that takes minutes. So these four share them out.
const PARTS: usize = 4;

fn with_more_chats() -> Application {
    app::testing::configure().with_env("MORE_CHATS", "true").create()
}

#[laravel::test(app = with_more_chats)]
async fn nobody_gets_in_at_the_first_part(app: Application) -> laravel::Result<()> {
    try_routes(&app, 0).await
}

#[laravel::test(app = with_more_chats)]
async fn nobody_gets_in_at_the_second_part(app: Application) -> laravel::Result<()> {
    try_routes(&app, 1).await
}

#[laravel::test(app = with_more_chats)]
async fn nobody_gets_in_at_the_third_part(app: Application) -> laravel::Result<()> {
    try_routes(&app, 2).await
}

#[laravel::test(app = with_more_chats)]
async fn nobody_gets_in_at_the_last_part(app: Application) -> laravel::Result<()> {
    try_routes(&app, 3).await
}

async fn try_routes(app: &Application, part: usize) -> laravel::Result<()> {
    let _disk = storage::fake("local")?;
    storage::disk("local")?.put(FILE, "Hi").await?;
    let sandbox = app.swap(Sandbox::fake());
    let _fake = NanoAgent::fake().reply_with(|_| "Done.".to_owned());
    let mut wrong = Vec::new();

    for (route, who) in ROUTES.iter().skip(part).step_by(PARTS) {
        let shut = World::new().await?;

        for visitor in VISITORS {
            let inside = may(*who, visitor);

            // These don't end for someone who gets in. What they do is tested in `spaces.rs`,
            // `notifications.rs` and `guests.rs`...
            if *route == "GET /feed" && visitor.has_account()
                || (route.ends_with("/watch") || *route == "GET /guest/{page}/feed") && inside
            {
                continue;
            }

            // Whoever gets in may change what the next one finds...
            let own = if inside { Some(World::new().await?) } else { None };
            sandbox.write_file("any", "a.txt", b"Hi").await?;
            let answer = own.as_ref().unwrap_or(&shut).visit(app, route, visitor).await;
            let status = answer.status().as_u16();
            let is_right = match visitor {
                // Closed, or without what it takes. That's for everyone alike...
                _ if *who == Anyone => status != 500,
                _ if inside => !matches!(status, 401 | 403 | 404 | 500),
                visitor if matches!(who, Guests | Participants | Editors | Admins) => {
                    status == if visitor.role().is_some() { 403 } else { 404 }
                }
                visitor if !visitor.has_account() => {
                    status == 401 || answer.header("location").is_some_and(|to| to.ends_with("/login"))
                }
                Visitor::Member | Visitor::Owner if matches!(who, TheirsInSight | MakerOrOwners) => status == 403,
                _ => status == 404,
            };

            if !is_right {
                wrong.push(format!("{route} as {visitor:?}: {status}"));
            }
        }
    }

    assert!(wrong.is_empty(), "{wrong:#?}");

    Ok(())
}

#[laravel::test]
async fn whoever_runs_the_install_gets_in(app: Application) -> laravel::Result<()> {
    app.swap(Sandbox::fake());
    let first = User::factory().create().await?;
    let world = World::new().await?;
    // They can only share an app of their own...
    RegisteredApp::query().update().user_id(Some(first.id)).await?;
    // There's only something to download once it's set up...
    create!(ChatApp {
        kind: ChatKind::Teams,
        workspace: "crew",
        workspace_name: "Crew",
        app: "crew",
        bot: "crew",
        encrypted_tokens: "",
    })
    .await?;
    let mut wrong = Vec::new();

    for (route, _) in ROUTES.iter().filter(|(_, who)| *who == Installer) {
        let status = world.ask(&app, route, Some(&first), None).await.status().as_u16();

        // Some lack what it takes, such as a key, but nobody was turned away...
        if !matches!(status, 200 | 302 | 303 | 422) {
            wrong.push(format!("{route}: {status}"));
        }
    }

    assert!(wrong.is_empty(), "{wrong:#?}");

    // The first is the only one, also when someone else owns a space...
    app.get("/settings/computers")
        .acting_as(&world.owner)
        .await
        .assert_not_found();

    Ok(())
}

#[laravel::test]
async fn no_page_tells_the_others_what_someone_uses(app: Application) -> laravel::Result<()> {
    app.swap(Sandbox::fake());
    let world = World::new().await?;

    for (route, who) in ROUTES {
        if !route.starts_with("GET ") || route.ends_with("/watch") || !matches!(who, SignedIn | Members) {
            continue;
        }

        for visitor in [Visitor::Member, Visitor::Owner] {
            let page = world.visit(&app, route, visitor).await;

            for secret in [
                "127.0.0.1:9",
                "Private notes",
                "Private steps",
                "Private laptop",
                "Private key ring",
                "@private",
                "private-mail@",
                "Private words",
                "private client",
                "Private username",
                "Private card",
                "Private workplace",
                "Private computer",
                "private-site.test",
                "sk-ant",
                "\"1234\"",
            ] {
                assert!(!page.text().contains(secret), "{route} shows {visitor:?} {secret}");
            }
        }
    }

    // They're there to be found, by the one they belong to...
    for (route, secret) in [
        ("GET /settings/connections", "Private notes"),
        ("GET /settings/connections", "private client"),
        ("GET /settings/skills/{skill}", "Private steps"),
        ("GET /settings/keychain", "Private username"),
        ("GET /settings/keychain", "Private card"),
        ("GET /settings/coding", "Private workplace"),
        ("GET /settings/my-computers", "Private computer"),
        ("GET /settings/models", "\"1234\""),
        ("GET /settings/general", "Private laptop"),
        ("GET /settings/login", "Private key ring"),
        ("GET /settings/messaging", "@private"),
        ("GET /settings/messaging", "private-mail@"),
        ("GET /settings/messaging", "Private words"),
    ] {
        let page = world.visit(&app, route, Visitor::Holder).await;
        assert!(page.text().contains(secret), "{route}");
    }

    Ok(())
}
