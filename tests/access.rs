//! Who gets in where. Every route is in the table below, so a new one can't be forgotten.

use std::collections::BTreeSet;

use app::actions::artifact_comments::{self, Said};
use app::actions::nanos::open_conversation;
use app::actions::tasks::Change;
use app::actions::{groups, invites, lists, members, nano_files, readings, spaces, tasks, voice};
use app::ai::nano_agent::NanoAgent;
use app::models::{
    ApprovalRule, AuditEntry, Block, CallStatus, Can, ChatAccount, ChatApp, ChatKind, Choice, CodingSession,
    CodingWorkplace, Did, Effect, FieldKind, Goal, GroupMessage, GuestLink, GuestRole, IncomingMail, MailAccount,
    McpServer, Meeting, MeetingService, MeetingStatus, Memory, ModelConnection, Nano, NanoPicture, OwnComputer, Page,
    PageGuest, PageKind, PagePicture, PageRevision, Passkey, Pause, PaymentCard, PhoneCall, Platform, Provider,
    PushSubscription, Question, QueuedMessage, Recording, RecordsPart, RecordsView, RegisteredApp, Routine, RuleKind,
    Run, SavedLogin, Screenshot, SharedFile, Skill, SpaceInvite, SpaceMember, SsoAccount, SsoSetting, Subagent,
    TaskChange, TaskPart, TaskStatus, TelegramAccount, Tidying, Trigger, Upload, User, WaitingMail,
};
use app::services::calls::talk::Line;
use app::services::sandbox::{Sandbox, ScreenOf};
use app::testing::join;
use laravel::ai::Agent;
use laravel::db::Json;
use laravel::model::{create, update};
use laravel::storage;
use laravel::testing::prelude::*;
use laravel::testing::{TestRequest, TestResponse};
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
    /// Whoever hired the nano, and the space's owners. The others know it's there.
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

/// What a request to a route leaves in the activity log.
#[derive(Clone, Copy, Debug, PartialEq)]
enum Logged {
    Logs(Did),
    /// The same, but it takes more than a request, such as a service that answers. The tests in this file do it.
    AsIn(Did, &'static str),
    /// Nothing, and why that's right.
    Nothing(&'static str),
}
use Logged::*;

const SHOWS: &str = "It only shows something.";
const IN_ITS_CHAT: &str = "It's in the chat, or work that is: who wrote or stopped what, and when.";
const KEPT_BESIDE_IT: &str = "What it was before, or who said it, is kept beside it, or it's only one small change.";
const THEIR_TASTE: &str = "It only changes how things look, sound or reach them.";
const A_STEP: &str = "It's a step on the way to something that's logged, or it changes nothing.";
const FROM_OUTSIDE: &str = "Another service tells us something. What comes of it is logged where it's done.";
const ONLY_A_NAME: &str = "It only changes what someone calls it.";
const COMES_BACK: &str = "It turns the computer off or on, which deletes nothing and whoever needs it does too.";

/// What no route causes, with the test that does.
const CAUSED_ELSEWHERE: &[(Did, &str)] = &[
    (Did::UsedTool, "activity"),
    (Did::LoginFailed, "activity"),
    (Did::PasswordReset, "activity"),
    (Did::BackupRestored, "backups"),
    (Did::Left, "activity"),
    (Did::InstallLogDownloaded, "activity"),
];

const ROUTES: &[(&str, Who, Logged)] = &[
    ("GET /invite", Anyone, Nothing(SHOWS)),
    ("POST /invite", Anyone, Nothing(A_STEP)),
    ("GET /login", Anyone, Nothing(SHOWS)),
    ("POST /login", Anyone, AsIn(Did::LoggedIn, "invites")),
    ("POST /login/passkey/challenge", Anyone, Nothing(A_STEP)),
    ("POST /login/passkey", Anyone, AsIn(Did::LoggedIn, "passkeys")),
    ("POST /login/sso", Anyone, Nothing(A_STEP)),
    ("GET /login/sso/callback", Anyone, AsIn(Did::SsoConnected, "sso")),
    ("GET /register", Anyone, Nothing(SHOWS)),
    ("POST /register", Anyone, AsIn(Did::Registered, "accounts")),
    ("POST /invite/account", Anyone, AsIn(Did::Registered, "invites")),
    ("GET /feed", Anyone, Nothing(SHOWS)),
    ("GET /api/calls/line", Anyone, Nothing(SHOWS)),
    // Whoever opens it shows who they are on the line itself...
    (
        "GET /api/own-computers/line",
        Anyone,
        AsIn(Did::OwnComputerConnected, "own_computers"),
    ),
    ("POST /api/calls/incoming", Anyone, Nothing(FROM_OUTSIDE)),
    ("POST /api/calls/incoming/code", Anyone, Nothing(FROM_OUTSIDE)),
    ("POST /api/calls/answered", Anyone, Nothing(FROM_OUTSIDE)),
    ("POST /api/telnyx", Anyone, Nothing(FROM_OUTSIDE)),
    ("POST /logout", SignedIn, Logs(Did::LoggedOut)),
    ("POST /invite/join", SignedIn, AsIn(Did::Joined, "invites")),
    ("GET /", SignedIn, Nothing(SHOWS)),
    ("GET /welcome", SignedIn, Nothing(SHOWS)),
    ("GET /welcome/{step}", SignedIn, Nothing(SHOWS)),
    ("DELETE /welcome", SignedIn, Nothing(A_STEP)),
    ("POST /welcome/model-test", SignedIn, Nothing(A_STEP)),
    ("DELETE /setup", SignedIn, Nothing(A_STEP)),
    ("GET /share", SignedIn, Nothing(SHOWS)),
    ("GET /nanos/new", SignedIn, Nothing(SHOWS)),
    ("POST /nanos", SignedIn, Logs(Did::NanoHired)),
    ("GET /import", SignedIn, Nothing(SHOWS)),
    ("POST /import/preview", SignedIn, Nothing(A_STEP)),
    ("POST /import", SignedIn, AsIn(Did::Imported, "imports")),
    ("GET /nanos/{nano}", Members, Nothing(SHOWS)),
    ("PATCH /nanos/{nano}", Members, Logs(Did::NanoChanged)),
    (
        "POST /nanos/{nano}/picture",
        Members,
        AsIn(Did::NanoChanged, "profiles"),
    ),
    ("GET /nanos/{nano}/pictures/{picture}", Members, Nothing(SHOWS)),
    ("POST /nanos/{nano}/messages", Members, Nothing(IN_ITS_CHAT)),
    ("GET /nanos/{nano}/uploads/{upload}", Members, Nothing(SHOWS)),
    ("POST /nanos/{nano}/approvals", Members, AsIn(Did::RuleMade, "people")),
    ("POST /nanos/{nano}/logins", Members, AsIn(Did::LoginGiven, "keychain")),
    ("POST /nanos/{nano}/payments", Members, Nothing(IN_ITS_CHAT)),
    ("POST /nanos/{nano}/stop", Members, Nothing(IN_ITS_CHAT)),
    ("POST /subagents/{subagent}/stop", TheirsInSight, Nothing(IN_ITS_CHAT)),
    (
        "POST /coding-sessions/{coding_session}/stop",
        TheirsInSight,
        Nothing(IN_ITS_CHAT),
    ),
    ("POST /goals/{goal}/pause", Theirs, Nothing(IN_ITS_CHAT)),
    ("POST /goals/{goal}/resume", Theirs, Nothing(IN_ITS_CHAT)),
    ("DELETE /goals/{goal}", Theirs, Nothing(IN_ITS_CHAT)),
    ("POST /questions/{question}/answer", Theirs, Nothing(IN_ITS_CHAT)),
    ("DELETE /meetings/{meeting}", Theirs, Nothing(IN_ITS_CHAT)),
    ("POST /calls/{phone_call}/messages", Theirs, Nothing(IN_ITS_CHAT)),
    ("DELETE /calls/{phone_call}", Theirs, Nothing(IN_ITS_CHAT)),
    ("POST /nanos/{nano}/queue", Members, Nothing(IN_ITS_CHAT)),
    ("POST /groups/{group}/queue", Members, Nothing(IN_ITS_CHAT)),
    ("PATCH /queued-messages/{queued_message}", Theirs, Nothing(IN_ITS_CHAT)),
    ("DELETE /queued-messages/{queued_message}", Theirs, Nothing(IN_ITS_CHAT)),
    (
        "PUT /queued-messages/{queued_message}/place",
        Theirs,
        Nothing(IN_ITS_CHAT),
    ),
    (
        "POST /queued-messages/{queued_message}/send",
        Theirs,
        Nothing(IN_ITS_CHAT),
    ),
    ("PUT /nanos/{nano}/model", Members, Logs(Did::ModelPicked)),
    ("PUT /nanos/{nano}/computer", Members, Nothing(COMES_BACK)),
    ("DELETE /nanos/{nano}/computer", Members, Logs(Did::ComputerReset)),
    (
        "POST /nanos/{nano}/computer/files",
        Members,
        AsIn(Did::FilesBrought, "bringing"),
    ),
    (
        "PUT /nanos/{nano}/tailnet",
        Members,
        AsIn(Did::TailnetJoined, "tailnets"),
    ),
    ("DELETE /nanos/{nano}/tailnet", Members, Logs(Did::TailnetLeft)),
    ("GET /nanos/{nano}/files", Members, Nothing(SHOWS)),
    ("POST /nanos/{nano}/files", Members, AsIn(Did::FileAdded, "computer")),
    ("DELETE /nanos/{nano}/files", Members, Logs(Did::FileDeleted)),
    ("GET /nanos/{nano}/files/image", Members, Nothing(SHOWS)),
    ("GET /nanos/{nano}/files/video", Members, Nothing(SHOWS)),
    ("GET /nanos/{nano}/screenshots/{screenshot}", Members, Nothing(SHOWS)),
    ("GET /nanos/{nano}/recordings/{recording}", Members, Nothing(SHOWS)),
    ("GET /nanos/{nano}/given/{shared_file}", Members, Nothing(SHOWS)),
    ("GET /nanos/{nano}/screen", Members, Nothing(SHOWS)),
    (
        "GET /nanos/{nano}/terminal",
        Members,
        AsIn(Did::TerminalOpened, "terminals"),
    ),
    ("GET /nanos/{nano}/talk", Members, Nothing(SHOWS)),
    ("POST /nanos/{nano}/archive", Members, Logs(Did::NanoArchived)),
    ("DELETE /nanos/{nano}/archive", Members, Logs(Did::NanoRestored)),
    ("POST /nanos/{nano}/read", Members, Nothing(THEIR_TASTE)),
    ("POST /nanos/{nano}/pin", Members, Nothing(THEIR_TASTE)),
    ("DELETE /nanos/{nano}/pin", Members, Nothing(THEIR_TASTE)),
    ("PUT /nanos/{nano}/pin/place", Members, Nothing(THEIR_TASTE)),
    ("DELETE /nanos/{nano}", MakerOrOwners, Logs(Did::NanoDeleted)),
    ("GET /nanos/{nano}/export", MakerOrOwners, Nothing(SHOWS)),
    ("POST /nanos/{nano}/export", MakerOrOwners, Logs(Did::NanoExported)),
    ("POST /nanos/{nano}/memories", Members, Logs(Did::MemoryAdded)),
    ("PATCH /memories/{memory}", Members, Logs(Did::MemoryChanged)),
    ("DELETE /memories/{memory}", Members, Logs(Did::MemoryDeleted)),
    (
        "POST /tidyings/{tidying}/restore",
        Members,
        AsIn(Did::MemoriesRestored, "tidying"),
    ),
    ("POST /nanos/{nano}/routines", Members, Logs(Did::RoutineMade)),
    ("PATCH /routines/{routine}", Members, Logs(Did::RoutineChanged)),
    ("POST /routines/{routine}/owner", Members, Logs(Did::RoutineTakenOver)),
    ("DELETE /routines/{routine}/run", Members, Nothing(IN_ITS_CHAT)),
    ("DELETE /routines/{routine}", Members, Logs(Did::RoutineDeleted)),
    ("POST /routines/{routine}/run", TheirsInSight, Nothing(IN_ITS_CHAT)),
    (
        "POST /routines/{routine}/vouch",
        TheirsInSight,
        Logs(Did::RoutineApproved),
    ),
    (
        "POST /routines/{routine}/webhook",
        TheirsInSight,
        Logs(Did::WebhookMade),
    ),
    (
        "DELETE /routines/{routine}/webhook",
        TheirsInSight,
        Logs(Did::WebhookRemoved),
    ),
    (
        "POST /routines/{routine}/github",
        TheirsInSight,
        Logs(Did::GithubConnected),
    ),
    (
        "DELETE /routines/{routine}/github",
        TheirsInSight,
        Logs(Did::GithubDisconnected),
    ),
    ("GET /groups/new", SignedIn, Nothing(SHOWS)),
    ("POST /groups", SignedIn, Logs(Did::GroupMade)),
    ("GET /groups/{group}", Members, Nothing(SHOWS)),
    ("PATCH /groups/{group}", Members, Logs(Did::GroupChanged)),
    ("DELETE /groups/{group}", MakerOrOwners, Logs(Did::GroupDeleted)),
    ("POST /groups/{group}/messages", Members, Nothing(IN_ITS_CHAT)),
    ("GET /groups/{group}/files/{shared_file}", Members, Nothing(SHOWS)),
    ("POST /groups/{group}/stop", Members, Nothing(IN_ITS_CHAT)),
    ("POST /groups/{group}/read", Members, Nothing(THEIR_TASTE)),
    ("POST /groups/{group}/pin", Members, Nothing(THEIR_TASTE)),
    ("DELETE /groups/{group}/pin", Members, Nothing(THEIR_TASTE)),
    ("PUT /groups/{group}/pin/place", Members, Nothing(THEIR_TASTE)),
    ("GET /groups/{group}/watch", Members, Nothing(SHOWS)),
    ("GET /approvals", SignedIn, Nothing(SHOWS)),
    ("GET /approvals/watch", SignedIn, Nothing(SHOWS)),
    ("POST /dictation", SignedIn, Nothing(THEIR_TASTE)),
    ("GET /pages/{page}", Members, Nothing(SHOWS)),
    ("PATCH /pages/{page}", Members, Logs(Did::ArtifactRenamed)),
    ("DELETE /pages/{page}", MakerOrOwners, Logs(Did::ArtifactDeleted)),
    ("GET /pages/{page}/pictures/{picture}", Members, Nothing(SHOWS)),
    ("POST /pages/{page}/records", Members, Nothing(KEPT_BESIDE_IT)),
    ("PATCH /pages/{page}/records/{record}", Members, Nothing(KEPT_BESIDE_IT)),
    (
        "DELETE /pages/{page}/records/{record}",
        Members,
        Nothing(KEPT_BESIDE_IT),
    ),
    // Clearing what's only theirs. Nobody can name another person there...
    ("DELETE /pages/{page}/data/mine", Members, Nothing(KEPT_BESIDE_IT)),
    ("PUT /pages/{page}/data", Members, Nothing(KEPT_BESIDE_IT)),
    // What went wrong for them. Nobody can name another person there either...
    ("POST /pages/{page}/problems", Members, Nothing(KEPT_BESIDE_IT)),
    ("DELETE /pages/{page}/problems", Members, Nothing(KEPT_BESIDE_IT)),
    ("POST /pages/{page}/messages", Members, Nothing(IN_ITS_CHAT)),
    ("POST /pages/{page}/comments", Members, Nothing(KEPT_BESIDE_IT)),
    ("POST /pages/{page}/comment-requests", Members, Nothing(IN_ITS_CHAT)),
    (
        "PATCH /artifact-comments/{artifact_comment}",
        Members,
        Nothing(KEPT_BESIDE_IT),
    ),
    (
        "DELETE /artifact-comments/{artifact_comment}",
        MakerOrOwners,
        Nothing(KEPT_BESIDE_IT),
    ),
    ("DELETE /pages/{page}/data", MakerOrOwners, Logs(Did::DataCleared)),
    ("GET /lists/{list}", Members, Nothing(SHOWS)),
    ("DELETE /lists/{list}", MakerOrOwners, Logs(Did::ListDeleted)),
    ("GET /lists/{list}/export", Members, Logs(Did::ListExported)),
    (
        "POST /lists/{list}/import",
        Members,
        AsIn(Did::RecordsImported, "lists"),
    ),
    (
        "POST /lists/{list}/records/{record}/restore",
        Members,
        Nothing(KEPT_BESIDE_IT),
    ),
    (
        "POST /lists/{list}/deletions/{deletion}/restore",
        Members,
        Nothing(KEPT_BESIDE_IT),
    ),
    (
        "DELETE /lists/{list}/imports/{import}",
        Members,
        AsIn(Did::ImportUndone, "lists"),
    ),
    ("GET /spaces/{space}/tasks", Members, Nothing(SHOWS)),
    ("POST /spaces/{space}/tasks", Members, Nothing(KEPT_BESIDE_IT)),
    ("PATCH /tasks/{task}", Members, Nothing(KEPT_BESIDE_IT)),
    ("DELETE /tasks/{task}", MakerOrOwners, Nothing(KEPT_BESIDE_IT)),
    ("POST /tasks/{task}/restore", Members, Nothing(KEPT_BESIDE_IT)),
    ("POST /tasks/{task}/comments", Members, Nothing(KEPT_BESIDE_IT)),
    (
        "DELETE /comments/{task_comment}",
        MakerOrOwners,
        Nothing(KEPT_BESIDE_IT),
    ),
    ("DELETE /moves/{task_change}", Members, Nothing(KEPT_BESIDE_IT)),
    ("POST /pages/{page}/versions", MakerOrOwners, Nothing(KEPT_BESIDE_IT)),
    ("PUT /pages/{page}/sheet", MakerOrOwners, Nothing(KEPT_BESIDE_IT)),
    ("PUT /pages/{page}/link", MakerOrOwners, Logs(Did::LinkShared)),
    ("DELETE /pages/{page}/link", MakerOrOwners, Logs(Did::LinkEnded)),
    (
        "POST /pages/{page}/guest-links",
        MakerOrOwners,
        Logs(Did::GuestLinkMade),
    ),
    (
        "DELETE /guest-links/{guest_link}",
        MakerOrOwners,
        Logs(Did::GuestLinkEnded),
    ),
    (
        "PUT /pages/{page}/guest-limit",
        MakerOrOwners,
        Logs(Did::GuestLimitChanged),
    ),
    (
        "PUT /pages/{page}/nanos/{other}",
        MakerOrOwners,
        Logs(Did::ArtifactOpened),
    ),
    ("PATCH /guests/{page_guest}", MakerOrOwners, Logs(Did::GuestRoleChanged)),
    ("DELETE /guests/{page_guest}", MakerOrOwners, Logs(Did::GuestRemoved)),
    ("GET /guests/{page_guest}/chat", Theirs, Nothing(SHOWS)),
    ("POST /guests/{page_guest}/chat", MakerOrOwners, Nothing(IN_ITS_CHAT)),
    ("DELETE /guests/{page_guest}/chat", Theirs, Nothing(IN_ITS_CHAT)),
    ("GET /guest/{page}/join", Anyone, Nothing(SHOWS)),
    ("POST /guest/{page}/join", Anyone, Nothing(A_STEP)),
    ("POST /guest/{page}", Anyone, AsIn(Did::GuestJoined, "guests")),
    ("GET /guest/{page}", Guests, Nothing(SHOWS)),
    ("DELETE /guest/{page}", Guests, Logs(Did::GuestLeft)),
    ("GET /guest/{page}/pictures/{picture}", Guests, Nothing(SHOWS)),
    ("GET /guest/{page}/feed", Guests, Nothing(SHOWS)),
    ("PUT /guest/{page}/data", Participants, Nothing(KEPT_BESIDE_IT)),
    ("POST /guest/{page}/messages", Participants, Nothing(IN_ITS_CHAT)),
    ("DELETE /guest/{page}/messages", Participants, Nothing(IN_ITS_CHAT)),
    ("POST /guest/{page}/versions", Editors, Nothing(KEPT_BESIDE_IT)),
    ("PUT /guest/{page}/sheet", Editors, Nothing(KEPT_BESIDE_IT)),
    ("POST /guest/{page}/comments", Participants, Nothing(KEPT_BESIDE_IT)),
    (
        "PATCH /guest/{page}/comments/{comment}",
        Participants,
        Nothing(KEPT_BESIDE_IT),
    ),
    (
        "DELETE /guest/{page}/comments/{comment}",
        Participants,
        Nothing(KEPT_BESIDE_IT),
    ),
    ("POST /guest/{page}/comment-requests", Editors, Nothing(IN_ITS_CHAT)),
    ("POST /guest/{page}/links", Admins, Logs(Did::GuestLinkMade)),
    ("DELETE /guest/{page}/links/{link}", Admins, Logs(Did::GuestLinkEnded)),
    (
        "PATCH /guest/{page}/guests/{guest}",
        Admins,
        Logs(Did::GuestRoleChanged),
    ),
    ("DELETE /guest/{page}/guests/{guest}", Admins, Logs(Did::GuestRemoved)),
    ("DELETE /guest/{page}/artifact", Admins, Logs(Did::ArtifactDeleted)),
    ("GET /p/frame", Anyone, Nothing(SHOWS)),
    ("GET /p/{key}", Anyone, Nothing(SHOWS)),
    ("GET /p/{key}/pictures/{picture}", Anyone, Nothing(SHOWS)),
    ("GET /settings", SignedIn, Nothing(SHOWS)),
    ("GET /settings/general", SignedIn, Nothing(SHOWS)),
    ("GET /settings/appearance", SignedIn, Nothing(SHOWS)),
    ("GET /settings/memory", SignedIn, Nothing(SHOWS)),
    ("GET /settings/space", SignedIn, Nothing(SHOWS)),
    // It's always the caller's own...
    ("GET /settings/my-computers", SignedIn, Nothing(SHOWS)),
    ("POST /settings/my-computers/codes", SignedIn, Nothing(A_STEP)),
    (
        "PUT /settings/my-computers/{own_computer}",
        Theirs,
        Logs(Did::OwnComputerChanged),
    ),
    (
        "DELETE /settings/my-computers/{own_computer}",
        Theirs,
        Logs(Did::OwnComputerRemoved),
    ),
    ("GET /settings/coding", SignedIn, Nothing(SHOWS)),
    ("DELETE /settings/coding", SignedIn, Logs(Did::CodingComputerDeleted)),
    (
        "GET /settings/coding/terminal",
        SignedIn,
        AsIn(Did::CodingTerminalOpened, "coding"),
    ),
    ("POST /settings/coding/workplaces", SignedIn, Logs(Did::WorkplaceAdded)),
    (
        "PUT /settings/coding/workplaces/{coding_workplace}",
        Theirs,
        Logs(Did::WorkplaceChanged),
    ),
    (
        "DELETE /settings/coding/workplaces/{coding_workplace}",
        Theirs,
        Logs(Did::WorkplaceDeleted),
    ),
    ("GET /settings/keychain", SignedIn, Nothing(SHOWS)),
    ("POST /settings/keychain", SignedIn, Logs(Did::LoginSaved)),
    ("PUT /settings/keychain/{saved_login}", Theirs, Logs(Did::LoginChanged)),
    (
        "DELETE /settings/keychain/{saved_login}",
        Theirs,
        Logs(Did::LoginDeleted),
    ),
    ("POST /settings/payment-cards", SignedIn, Logs(Did::CardSaved)),
    (
        "PUT /settings/payment-cards/{payment_card}",
        Theirs,
        Logs(Did::CardChanged),
    ),
    (
        "DELETE /settings/payment-cards/{payment_card}",
        Theirs,
        Logs(Did::CardDeleted),
    ),
    ("GET /settings/skills", SignedIn, Nothing(SHOWS)),
    ("POST /settings/skills", SignedIn, Logs(Did::SkillAdded)),
    ("GET /settings/skills/new", SignedIn, Nothing(SHOWS)),
    ("GET /settings/skills/github", SignedIn, Nothing(SHOWS)),
    (
        "POST /settings/skills/github",
        SignedIn,
        AsIn(Did::SkillAdded, "skills"),
    ),
    ("GET /settings/skills/starters/{name}", SignedIn, Nothing(SHOWS)),
    (
        "POST /settings/skills/starters/{name}",
        SignedIn,
        AsIn(Did::SkillAdded, "skills"),
    ),
    ("GET /settings/skills/{skill}", Theirs, Nothing(SHOWS)),
    (
        "PUT /settings/skills/{skill}",
        Theirs,
        AsIn(Did::SkillChanged, "skills"),
    ),
    ("PATCH /settings/skills/{skill}", Theirs, Logs(Did::SkillChanged)),
    ("DELETE /settings/skills/{skill}", Theirs, Logs(Did::SkillDeleted)),
    (
        "POST /settings/skills/{skill}/vouch",
        Theirs,
        AsIn(Did::SkillApproved, "skills"),
    ),
    ("GET /settings/skills/{skill}/update", Theirs, Nothing(SHOWS)),
    (
        "PUT /settings/skills/{skill}/update",
        Theirs,
        AsIn(Did::SkillChanged, "skills"),
    ),
    ("GET /settings/computers", Installer, Nothing(SHOWS)),
    ("PUT /settings/computers", Installer, AsIn(Did::PlaceChosen, "places")),
    (
        "PUT /settings/computers/{place}/key",
        Installer,
        AsIn(Did::PlaceConnected, "places"),
    ),
    (
        "DELETE /settings/computers/{place}/key",
        Installer,
        AsIn(Did::PlaceDisconnected, "places"),
    ),
    ("POST /settings/computers/{place}/test", Installer, Nothing(A_STEP)),
    (
        "DELETE /settings/computers/{place}",
        Installer,
        AsIn(Did::PlaceCleared, "places"),
    ),
    (
        "POST /settings/computers/{place}/files",
        Installer,
        AsIn(Did::PlaceFilesBrought, "bringing"),
    ),
    ("GET /settings/backups", Installer, Nothing(SHOWS)),
    ("PUT /settings/backups", Installer, Logs(Did::BackupsPlanned)),
    (
        "POST /settings/backups",
        Installer,
        AsIn(Did::BackupMade, "backup_schedule"),
    ),
    (
        "DELETE /settings/backups/{backup}",
        Installer,
        AsIn(Did::BackupDeleted, "backup_schedule"),
    ),
    ("POST /settings/backups/{backup}/download", Installer, Nothing(A_STEP)),
    (
        "GET /settings/backups/{backup}/download",
        Installer,
        AsIn(Did::BackupDownloaded, "backup_schedule"),
    ),
    ("GET /settings/activity", SignedIn, Nothing(SHOWS)),
    ("PUT /settings/activity", Installer, Logs(Did::KeptForChanged)),
    ("GET /settings/activity/file", SignedIn, Logs(Did::LogDownloaded)),
    ("GET /settings/privacy", SignedIn, Nothing(SHOWS)),
    ("PUT /settings/artifacts", Installer, Logs(Did::InstallChanged)),
    ("POST /settings/privacy/notice", Installer, Nothing(A_STEP)),
    ("DELETE /settings/privacy/notice", Installer, Nothing(A_STEP)),
    ("GET /settings/search", SignedIn, Nothing(SHOWS)),
    ("PUT /settings/search", Installer, Logs(Did::ServiceSetUp)),
    ("DELETE /settings/search/key", Installer, Logs(Did::ServiceRemoved)),
    ("GET /settings/calls", SignedIn, Nothing(SHOWS)),
    ("PUT /settings/calls", Installer, AsIn(Did::ServiceSetUp, "calls")),
    ("DELETE /settings/calls", Installer, Logs(Did::ServiceRemoved)),
    (
        "POST /settings/calls/phone",
        SignedIn,
        AsIn(Did::ChatLinked, "incoming_calls"),
    ),
    (
        "PATCH /settings/calls/phone",
        SignedIn,
        AsIn(Did::ChatSwitched, "incoming_calls"),
    ),
    ("DELETE /settings/calls/phone", SignedIn, Logs(Did::ChatUnlinked)),
    ("GET /settings/history", SignedIn, Nothing(SHOWS)),
    ("GET /settings/history/tools", SignedIn, Nothing(SHOWS)),
    (
        "POST /settings/history",
        SignedIn,
        AsIn(Did::HistoryStarted, "work_history"),
    ),
    (
        "PATCH /settings/history",
        SignedIn,
        AsIn(Did::HistoryChanged, "work_history"),
    ),
    (
        "DELETE /settings/history",
        SignedIn,
        AsIn(Did::HistoryEnded, "work_history"),
    ),
    ("GET /settings/meetings", SignedIn, Nothing(SHOWS)),
    ("PUT /settings/meetings", Installer, AsIn(Did::ServiceSetUp, "meetings")),
    ("DELETE /settings/meetings", Installer, Logs(Did::ServiceRemoved)),
    ("GET /settings/usage", SignedIn, Nothing(SHOWS)),
    ("PUT /settings/spending-limit", SignedIn, Logs(Did::LimitChanged)),
    ("POST /settings/pause", SignedIn, Logs(Did::Paused)),
    ("DELETE /settings/pause", SignedIn, Logs(Did::Resumed)),
    ("GET /settings/models", SignedIn, Nothing(SHOWS)),
    ("POST /settings/models", SignedIn, AsIn(Did::ModelConnected, "models")),
    (
        "GET /settings/chatgpt/sign-in",
        SignedIn,
        AsIn(Did::ModelConnected, "chatgpt"),
    ),
    ("POST /settings/chatgpt/sign-in", SignedIn, Nothing(A_STEP)),
    ("PUT /settings/main-model", SignedIn, Logs(Did::ModelPicked)),
    ("PUT /settings/backup-model", SignedIn, Logs(Did::ModelPicked)),
    ("PUT /settings/picture-model", SignedIn, Logs(Did::ModelPicked)),
    (
        "PUT /settings/special-models/{specialty}",
        SignedIn,
        Logs(Did::ModelPicked),
    ),
    ("PUT /settings/effort", SignedIn, Nothing(THEIR_TASTE)),
    ("PUT /settings/summaries", SignedIn, Nothing(THEIR_TASTE)),
    ("GET /settings/timezone", SignedIn, Nothing(SHOWS)),
    ("PUT /settings/timezone", SignedIn, Nothing(THEIR_TASTE)),
    ("GET /settings/approvals", SignedIn, Nothing(SHOWS)),
    ("PUT /settings/approvals", SignedIn, Logs(Did::ModeChanged)),
    ("PUT /settings/approval-model", SignedIn, Logs(Did::ModelPicked)),
    ("POST /settings/approval-rules", SignedIn, Logs(Did::RuleMade)),
    ("GET /settings/connections", SignedIn, Nothing(SHOWS)),
    (
        "POST /settings/connections",
        SignedIn,
        AsIn(Did::AppConnected, "connections"),
    ),
    ("GET /settings/connections/apis/new", SignedIn, Nothing(SHOWS)),
    ("POST /settings/connections/apis/preview", SignedIn, Nothing(A_STEP)),
    (
        "POST /settings/connections/apis",
        SignedIn,
        AsIn(Did::AppConnected, "apis"),
    ),
    (
        "POST /settings/registered-apps",
        SignedIn,
        AsIn(Did::AppRegistered, "registered_apps"),
    ),
    (
        "PUT /settings/registered-apps/{registered_app}",
        Theirs,
        AsIn(Did::AppRegistered, "registered_apps"),
    ),
    (
        "POST /settings/registered-apps/{registered_app}/share",
        Installer,
        AsIn(Did::InstallChanged, "registered_apps"),
    ),
    (
        "DELETE /settings/registered-apps/{registered_app}",
        Theirs,
        Logs(Did::AppRegistrationRemoved),
    ),
    (
        "PUT /settings/composio",
        Installer,
        AsIn(Did::ServiceSetUp, "managed_apps"),
    ),
    ("DELETE /settings/composio", Installer, Logs(Did::ServiceRemoved)),
    (
        "POST /settings/composio/apps",
        SignedIn,
        AsIn(Did::AppConnected, "managed_apps"),
    ),
    (
        "GET /settings/composio/callback",
        SignedIn,
        AsIn(Did::AppConnected, "managed_apps"),
    ),
    ("GET /nanos/{nano}/watch", Members, Nothing(SHOWS)),
    ("GET /settings/voice", SignedIn, Nothing(SHOWS)),
    ("PATCH /settings/voice", SignedIn, Nothing(THEIR_TASTE)),
    ("PUT /settings/voice/model", SignedIn, Logs(Did::ModelPicked)),
    ("PUT /settings/voice/speaker", SignedIn, Logs(Did::ModelPicked)),
    ("PUT /settings/voice/live", SignedIn, Logs(Did::ModelPicked)),
    ("POST /settings/voice/sample", SignedIn, Nothing(THEIR_TASTE)),
    ("POST /nanos/{nano}/readings", Members, Nothing(THEIR_TASTE)),
    ("POST /groups/{group}/readings", Members, Nothing(THEIR_TASTE)),
    ("GET /readings/{reading}/{piece}", Theirs, Nothing(SHOWS)),
    ("DELETE /readings/{reading}", SignedIn, Nothing(THEIR_TASTE)),
    ("GET /settings/messaging", SignedIn, Nothing(SHOWS)),
    ("POST /settings/messaging/code", SignedIn, Nothing(A_STEP)),
    ("PATCH /settings/messaging/account", Theirs, Logs(Did::ChatSwitched)),
    ("DELETE /settings/messaging/account", Theirs, Logs(Did::ChatUnlinked)),
    (
        "PUT /settings/messaging/bot",
        Installer,
        AsIn(Did::ServiceSetUp, "telegram"),
    ),
    ("DELETE /settings/messaging/bot", Installer, Logs(Did::ServiceRemoved)),
    (
        "PUT /settings/messaging/apps/slack",
        Installer,
        AsIn(Did::ServiceSetUp, "slack"),
    ),
    (
        "PATCH /settings/messaging/apps/slack",
        Installer,
        AsIn(Did::ServiceSetUp, "slack"),
    ),
    (
        "PUT /settings/messaging/apps/whatsapp",
        Installer,
        AsIn(Did::ServiceSetUp, "whatsapp"),
    ),
    (
        "PUT /settings/messaging/apps/teams",
        Installer,
        AsIn(Did::ServiceSetUp, "teams"),
    ),
    (
        "PUT /settings/messaging/apps/lark",
        Installer,
        AsIn(Did::ServiceSetUp, "lark"),
    ),
    ("GET /settings/messaging/apps/teams/package", Installer, Nothing(SHOWS)),
    (
        "PUT /settings/messaging/apps/sms",
        Installer,
        AsIn(Did::ServiceSetUp, "sms"),
    ),
    (
        "DELETE /settings/messaging/apps/{chat_app}",
        Installer,
        Logs(Did::ServiceRemoved),
    ),
    (
        "POST /settings/messaging/apps/{chat_app}/code",
        SignedIn,
        Nothing(A_STEP),
    ),
    (
        "PATCH /settings/messaging/apps/{chat_app}/account",
        Theirs,
        Logs(Did::ChatSwitched),
    ),
    (
        "DELETE /settings/messaging/apps/{chat_app}/account",
        Theirs,
        Logs(Did::ChatUnlinked),
    ),
    (
        "PUT /settings/messaging/mailbox",
        Installer,
        AsIn(Did::ServiceSetUp, "mail"),
    ),
    (
        "DELETE /settings/messaging/mailbox",
        Installer,
        Logs(Did::ServiceRemoved),
    ),
    ("POST /settings/messaging/address/code", SignedIn, Nothing(A_STEP)),
    (
        "POST /settings/messaging/address",
        SignedIn,
        AsIn(Did::ChatLinked, "mail"),
    ),
    ("PATCH /settings/messaging/address", Theirs, Logs(Did::ChatSwitched)),
    ("DELETE /settings/messaging/address", Theirs, Logs(Did::ChatUnlinked)),
    ("DELETE /settings/messaging/address/notes", Theirs, Nothing(THEIR_TASTE)),
    (
        "POST /settings/messaging/mails/{waiting_mail}",
        Theirs,
        AsIn(Did::MailPassedOn, "mail"),
    ),
    (
        "DELETE /settings/messaging/mails/{waiting_mail}",
        Theirs,
        Logs(Did::MailDiscarded),
    ),
    ("GET /settings/login", SignedIn, Nothing(SHOWS)),
    ("POST /payments/confirm", SignedIn, Nothing(A_STEP)),
    ("POST /payments/confirm/passkey", SignedIn, Nothing(A_STEP)),
    ("POST /payments/confirm/passkey/challenge", SignedIn, Nothing(A_STEP)),
    ("POST /payments/confirm/sso", SignedIn, Nothing(A_STEP)),
    ("POST /settings/login/confirm", SignedIn, Nothing(A_STEP)),
    ("POST /settings/login/confirm/passkey", SignedIn, Nothing(A_STEP)),
    (
        "POST /settings/login/confirm/passkey/challenge",
        SignedIn,
        Nothing(A_STEP),
    ),
    (
        "PUT /settings/login/password",
        SignedIn,
        AsIn(Did::PasswordChanged, "devices"),
    ),
    (
        "DELETE /settings/login/devices",
        SignedIn,
        AsIn(Did::LoggedOutElsewhere, "devices"),
    ),
    ("POST /settings/login/confirm/sso", SignedIn, Nothing(A_STEP)),
    ("POST /settings/login/sso", SignedIn, Nothing(A_STEP)),
    (
        "DELETE /settings/login/sso",
        SignedIn,
        AsIn(Did::SsoDisconnected, "sso"),
    ),
    ("GET /settings/sso", Installer, Nothing(SHOWS)),
    ("PUT /settings/sso", Installer, AsIn(Did::SsoSetUp, "sso")),
    ("DELETE /settings/sso", Installer, AsIn(Did::SsoTurnedOff, "sso")),
    (
        "DELETE /settings/sso/accounts/{sso_account}",
        Installer,
        AsIn(Did::SsoEnded, "sso"),
    ),
    ("POST /settings/sso/required", Installer, AsIn(Did::SsoRequired, "sso")),
    (
        "DELETE /settings/sso/required",
        Installer,
        AsIn(Did::SsoNotRequired, "sso"),
    ),
    ("POST /settings/passkeys", SignedIn, AsIn(Did::PasskeyAdded, "passkeys")),
    ("POST /settings/passkeys/challenge", SignedIn, Nothing(A_STEP)),
    ("PATCH /settings/passkeys/{passkey}", Theirs, Nothing(ONLY_A_NAME)),
    (
        "DELETE /settings/passkeys/{passkey}",
        Theirs,
        AsIn(Did::PasskeyRemoved, "passkeys"),
    ),
    ("PUT /settings/learning", SignedIn, Logs(Did::SettingChanged)),
    ("PUT /settings/tidying", SignedIn, Logs(Did::SettingChanged)),
    ("GET /settings/notifications", SignedIn, Nothing(SHOWS)),
    ("PUT /settings/notifications", SignedIn, Nothing(THEIR_TASTE)),
    ("POST /settings/notifications/devices", SignedIn, Nothing(THEIR_TASTE)),
    (
        "DELETE /settings/notifications/devices/{push_subscription}",
        Theirs,
        Nothing(THEIR_TASTE),
    ),
    ("POST /api/telegram", Anyone, Nothing(FROM_OUTSIDE)),
    ("GET /api/whatsapp", Anyone, Nothing(SHOWS)),
    ("POST /api/whatsapp", Anyone, Nothing(FROM_OUTSIDE)),
    ("POST /api/teams", Anyone, Nothing(FROM_OUTSIDE)),
    ("POST /spaces", SignedIn, Logs(Did::SpaceMade)),
    ("POST /spaces/{space}/memories", Members, Logs(Did::MemoryAdded)),
    ("POST /spaces/{space}/open", Members, Nothing(THEIR_TASTE)),
    ("PATCH /spaces/{space}", Owners, Logs(Did::SpaceRenamed)),
    ("POST /spaces/{space}/invites", Owners, Logs(Did::InviteMade)),
    ("DELETE /spaces/{space}", Owners, Logs(Did::SpaceDeleted)),
    ("DELETE /invites/{space_invite}", Owners, Logs(Did::InviteCancelled)),
    ("PUT /members/{space_member}/owner", Owners, Logs(Did::OwnerMade)),
    (
        "DELETE /members/{space_member}",
        TheirsOrOwners,
        Logs(Did::MemberRemoved),
    ),
    (
        "PUT /settings/models/{model_connection}",
        Theirs,
        AsIn(Did::ModelConnectionChanged, "models"),
    ),
    ("POST /settings/models/{model_connection}/test", Theirs, Nothing(A_STEP)),
    (
        "DELETE /settings/models/{model_connection}",
        Theirs,
        Logs(Did::ModelDisconnected),
    ),
    (
        "PATCH /settings/approval-rules/{approval_rule}",
        Theirs,
        Logs(Did::RuleChanged),
    ),
    (
        "DELETE /settings/approval-rules/{approval_rule}",
        Theirs,
        Logs(Did::RuleDeleted),
    ),
    ("GET /settings/connections/{mcp_server}", Theirs, Nothing(SHOWS)),
    (
        "PATCH /settings/connections/{mcp_server}",
        Theirs,
        Logs(Did::AppChanged),
    ),
    (
        "PUT /settings/connections/{mcp_server}/tools",
        Theirs,
        AsIn(Did::AppToolsRuled, "connections"),
    ),
    (
        "POST /settings/connections/{mcp_server}/sign-in",
        Theirs,
        AsIn(Did::AppSignedIn, "connections"),
    ),
    ("POST /settings/connections/{mcp_server}/check", Theirs, Nothing(A_STEP)),
    (
        "DELETE /settings/connections/{mcp_server}",
        Theirs,
        Logs(Did::AppDisconnected),
    ),
    ("POST /api/webhooks/{webhook}", Anyone, Nothing(FROM_OUTSIDE)),
    ("POST /api/github/{github}", Anyone, Nothing(FROM_OUTSIDE)),
    ("GET /oauth/client.json", Anyone, Nothing(SHOWS)),
    ("GET /auth/callback", Anyone, AsIn(Did::ModelConnected, "chatgpt")),
    (
        "GET /settings/connections/callback",
        SignedIn,
        AsIn(Did::AppConnected, "connections"),
    ),
    ("GET /{fallback}", Anyone, Nothing(SHOWS)),
    ("GET /api/{fallback}", Anyone, Nothing(SHOWS)),
    // The framework's own...
    ("GET /_workflow/resume", Anyone, Nothing(SHOWS)),
    ("POST /_workflow/resume", Anyone, Nothing(FROM_OUTSIDE)),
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
        let run = create!(Run {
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

    fn id(&self, name: &str) -> u64 {
        self.ids.iter().find(|(own, _)| *own == name).expect("one of them").1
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

    /// A request to a route, by someone with an account, a guest or nobody.
    fn request(&self, app: &Application, route: &str, person: Option<&User>, guest: Option<GuestRole>) -> TestRequest {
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

        match guest {
            Some(role) => request.cookie("guest", token(self.id("{page}"), role)),
            None => request,
        }
    }

    async fn ask(
        &self,
        app: &Application,
        route: &str,
        person: Option<&User>,
        guest: Option<GuestRole>,
    ) -> TestResponse {
        let request = self.request(app, route, person, guest);
        let (method, path) = route.split_once(' ').expect("a method and a path");
        let page = self.id("{page}");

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
    let table: BTreeSet<String> = ROUTES.iter().map(|(route, ..)| (*route).to_owned()).collect();

    assert_eq!(routes, table);
}

/// Every route takes a few worlds, and one after the other that takes minutes. So these four share them out.
const PARTS: usize = 4;

#[laravel::test]
async fn nobody_gets_in_at_the_first_part(app: Application) -> laravel::Result<()> {
    try_routes(&app, 0).await
}

#[laravel::test]
async fn nobody_gets_in_at_the_second_part(app: Application) -> laravel::Result<()> {
    try_routes(&app, 1).await
}

#[laravel::test]
async fn nobody_gets_in_at_the_third_part(app: Application) -> laravel::Result<()> {
    try_routes(&app, 2).await
}

#[laravel::test]
async fn nobody_gets_in_at_the_last_part(app: Application) -> laravel::Result<()> {
    try_routes(&app, 3).await
}

async fn try_routes(app: &Application, part: usize) -> laravel::Result<()> {
    let _disk = storage::fake("local")?;
    storage::disk("local")?.put(FILE, "Hi").await?;
    let sandbox = app.swap(Sandbox::fake());
    let _fake = NanoAgent::fake().reply_with(|_| "Done.".to_owned());
    let mut wrong = Vec::new();

    for (route, who, _) in ROUTES.iter().skip(part).step_by(PARTS) {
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

    for (route, ..) in ROUTES.iter().filter(|(_, who, _)| *who == Installer) {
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

    for (route, who, _) in ROUTES {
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

/// What to send so a route does what it's for, after whatever that needs first.
async fn what_it_takes(route: &str, world: &World) -> laravel::Result<Value> {
    let id = |name: &str| world.id(name);
    let space_id = id("{space}");
    let memory = Memory::find_or_fail(id("{memory}")).await?;
    let page = Page::find_or_fail(id("{page}")).await?;
    let routine = Routine::find_or_fail(id("{routine}")).await?;
    let model = json!({ "connection_id": id("{model_connection}"), "model": "llama" });
    let workplace = json!({
        "name": "Shop", "agent": "claude", "repository": "ann/shop", "all_nanos": true, "nano_ids": [],
        "asks": true, "follows_pulls": false,
    });
    let login = json!({
        "site": "https://private-site.test", "username": "ann", "password": "secret", "without_codes": false,
        "all_nanos": true, "nano_ids": [], "asks": true,
    });
    let card = json!({
        "name": "Blue", "number": "4242424242424242", "expiry": "04/99", "holder": "Ann", "all_nanos": true,
        "nano_ids": [],
    });

    Ok(match route {
        "POST /nanos" => json!({ "space_id": space_id, "name": "Otto" }),
        "PATCH /nanos/{nano}" => json!({ "color": "#12ab9f" }),
        "POST /nanos/{nano}/export" => {
            let (nano, holder) = (Nano::find_or_fail(id("{nano}")).await?, &world.holder);
            let draft = nano_files::draft(&nano, holder).await?.expect("something to save");

            json!({ "seen": serde_json::to_value(draft)?["seen"] })
        }
        "PUT /nanos/{nano}/model"
        | "PUT /settings/main-model"
        | "PUT /settings/backup-model"
        | "PUT /settings/approval-model" => model,
        "POST /nanos/{nano}/memories" | "POST /spaces/{space}/memories" => json!({ "text": "Likes oats." }),
        "PATCH /memories/{memory}" => json!({ "text": "Likes oats.", "seen": memory.text }),
        "POST /groups" => json!({ "name": "Tea", "nanos": [id("{nano}"), id("{other}")] }),
        "PATCH /groups/{group}" => json!({ "name": "Tea" }),
        "POST /nanos/{nano}/routines" => {
            json!({ "name": "Tea", "instruction": "Say tea.", "when": { "kind": "manual" } })
        }
        "PATCH /routines/{routine}" => json!({ "active": false }),
        "POST /routines/{routine}/vouch" => json!({
            "name": routine.name, "instruction": routine.instruction, "only_when": [], "github": [], "check": null,
        }),
        "PATCH /pages/{page}" => json!({ "title": "Tea" }),
        "PUT /pages/{page}/link" => json!({ "revision": page.revision, "follows": true }),
        "POST /pages/{page}/guest-links" => json!({ "role": "viewer" }),
        "PATCH /guests/{page_guest}" | "PATCH /guest/{page}/guests/{guest}" => json!({ "role": "participant" }),
        "POST /guest/{page}/links" | "PUT /pages/{page}/nanos/{other}" => json!({ "role": "participant" }),
        "PUT /pages/{page}/guest-limit" => json!({ "messages_a_day": 5 }),
        "POST /spaces" | "PATCH /spaces/{space}" => json!({ "name": "The garden" }),
        "DELETE /spaces/{space}" => json!({ "name": "The house" }),
        "POST /settings/skills" => json!({ "name": "Tea", "description": "How to make tea", "steps": "Boil water." }),
        "PATCH /settings/skills/{skill}" => json!({ "active": false }),
        "PUT /settings/learning" => json!({ "learn": false }),
        "PUT /settings/tidying" => json!({ "tidy": false }),
        "PUT /settings/activity" => json!({ "kept_for": "forever" }),
        "PUT /settings/spending-limit" => json!({ "limit": 5.0 }),
        "PUT /settings/backups" => json!({ "enabled": true, "days": [1], "time": "03:00", "keep": 3 }),
        "PUT /settings/approvals" => json!({ "mode": "ask" }),
        "POST /settings/approval-rules" => json!({ "kind": "tool", "value": "write_file", "effect": "ask" }),
        "PATCH /settings/approval-rules/{approval_rule}" => json!({ "effect": "allow" }),
        "PUT /settings/artifacts" => json!({ "loads_libraries": false }),
        "POST /settings/coding/workplaces" | "PUT /settings/coding/workplaces/{coding_workplace}" => workplace,
        "PUT /settings/my-computers/{own_computer}" => {
            json!({ "name": "Laptop", "all_nanos": true, "nano_ids": [], "asks": true })
        }
        "POST /settings/keychain" | "PUT /settings/keychain/{saved_login}" => login,
        "POST /settings/payment-cards" | "PUT /settings/payment-cards/{payment_card}" => card,
        "PUT /settings/search" => json!({ "service": "keenable" }),
        "PATCH /settings/messaging/account"
        | "PATCH /settings/messaging/apps/{chat_app}/account"
        | "PATCH /settings/messaging/address" => json!({ "nano_id": id("{other}") }),
        "PATCH /settings/connections/{mcp_server}" => json!({ "name": "Notes" }),
        _ => json!({}),
    })
}

#[laravel::test]
async fn every_route_logs_what_it_says(app: Application) -> laravel::Result<()> {
    let _disk = storage::fake("local")?;
    storage::disk("local")?.put(FILE, "Hi").await?;
    let sandbox = app.swap(Sandbox::fake());
    let _fake = NanoAgent::fake().reply_with(|_| "Done.".to_owned());
    let first = User::factory().create().await?;
    let mut wrong = Vec::new();

    for (route, who, logged) in ROUTES {
        let Logs(did) = *logged else { continue };
        let world = World::new().await?;
        sandbox.write_file("any", "a.txt", b"Hi").await?;
        let (method, _) = route.split_once(' ').expect("a method and a path");
        let (person, guest) = match who {
            Installer => (Some(&first), None),
            Owners | TheirsOrOwners => (Some(&world.owner), None),
            Guests | Participants | Editors | Admins => (None, Some(GuestRole::Admin)),
            _ => (Some(&world.holder), None),
        };
        for person in [&world.holder, &world.owner] {
            spaces::open(person, world.id("{space}")).await?;
        }
        // The space that's open is on the person...
        let person = match person {
            Some(person) => Some(User::find_or_fail(person.id).await?),
            None => None,
        };
        let before = AuditEntry::query().max(AuditEntry::id).await?.unwrap_or(0);
        let sent = what_it_takes(route, &world).await?;
        let request = world.request(&app, route, person.as_ref(), guest);
        let answer = if method == "GET" {
            request.await
        } else {
            request.json(sent).await
        };
        let entries = AuditEntry::query().filter(AuditEntry::id.gt(before)).get().await?;
        let by = person.as_ref().map(|person| person.id);

        for entry in &entries {
            let words = format!("{:?}{:?}{:?}", entry.tool, entry.site, entry.detail);

            // All that was sent, and what there was before...
            for written in [
                "Tea", "tea", "Otto", "garden", "house", "rivate", "secret", "4242", "ann", "a-key",
            ] {
                assert!(!words.contains(written), "{route} keeps {words}");
            }
        }

        if !entries.iter().any(|entry| entry.did == did && entry.user_id == by) {
            let found: Vec<_> = entries.iter().map(|entry| (entry.did, entry.user_id)).collect();
            let errors = answer.text().chars().take(300).collect::<String>();
            wrong.push(format!("{route}: {} {found:?} {errors}", answer.status()));
        }
    }

    assert!(wrong.is_empty(), "{wrong:#?}");

    Ok(())
}

#[test]
fn every_kind_of_entry_is_caused_by_a_test() {
    let folder = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("tests");
    let elsewhere = ROUTES.iter().filter_map(|(_, _, logged)| match logged {
        AsIn(did, file) => Some((*did, *file)),
        _ => None,
    });

    for (did, file) in elsewhere.chain(CAUSED_ELSEWHERE.iter().copied()) {
        let tests = std::fs::read_to_string(folder.join(format!("{file}.rs"))).expect("the tests");
        assert!(
            tests.contains(&format!("Did::{did:?}")),
            "tests/{file}.rs doesn't look for {did:?}"
        );
    }

    for did in Did::ALL {
        let is_caused = ROUTES
            .iter()
            .any(|(_, _, logged)| matches!(logged, Logs(other) | AsIn(other, _) if other == did))
            || CAUSED_ELSEWHERE.iter().any(|(other, _)| other == did);
        assert!(is_caused, "nothing causes {did:?}");
    }
}
