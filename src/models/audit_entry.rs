use laravel::model::model;
use laravel::prelude::*;
use laravel::time::Timestamp;
use serde::{Deserialize, Serialize};

/// Something that a person, a guest or a nano did. It's only ever added, with `actions::audit`.
///
/// It holds numbers and words of ours, and nothing that anyone wrote. What the numbers stand for is looked up when
/// someone reads it, who may not be allowed to see all of it.
#[model]
pub struct AuditEntry {
    pub id: u64,
    /// Empty for what's only someone's own, such as their rules, and for what's about the whole install.
    pub space_id: Option<u64>,
    /// Who did it, or whom the nano worked for. For what a guest had a nano do, that's whoever pays for it.
    pub user_id: Option<u64>,
    pub guest_id: Option<u64>,
    pub nano_id: Option<u64>,
    pub run_id: Option<u64>,
    pub area: Area,
    pub did: Did,
    /// The tool, if a nano did it. One of a connected server is under the server's own name for it, and only its
    /// person gets to see that.
    pub tool: Option<String>,
    /// Who let the nano do it, or didn't.
    pub decision: Option<Decision>,
    pub about: Option<About>,
    pub about_id: Option<u64>,
    /// Where a web address led, without the rest of it.
    pub site: Option<String>,
    /// Which one of something that's ours, such as a mode or a setting. Never what someone typed.
    pub detail: Option<String>,
    /// What a nano was called that's gone.
    pub last_name: Option<String>,
    /// Whether the space's owners only see that it happened, and not what it was about.
    #[default]
    pub is_private: bool,
    pub created_at: Timestamp,
}

/// What something is about, to pick from.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, Serialize, Deserialize, Enum)]
#[serde(rename_all = "snake_case")]
pub enum Area {
    Computer,
    Web,
    Apps,
    Talk,
    Money,
    Knowledge,
    Making,
    Crew,
    Coding,
    Sharing,
    Space,
    Settings,
    /// Everyone's own account. Whoever runs the install sees these too.
    Account,
    /// What's about the whole install, for whoever runs it.
    Install,
}

impl Area {
    pub const ALL: [Self; 14] = [
        Self::Computer,
        Self::Web,
        Self::Apps,
        Self::Talk,
        Self::Money,
        Self::Knowledge,
        Self::Making,
        Self::Crew,
        Self::Coding,
        Self::Sharing,
        Self::Space,
        Self::Settings,
        Self::Account,
        Self::Install,
    ];

    pub const fn label(self) -> &'static str {
        match self {
            Self::Computer => "Computers and files",
            Self::Web => "The web",
            Self::Apps => "Connected apps",
            Self::Talk => "Mail, calls and meetings",
            Self::Money => "Saved logins and payments",
            Self::Knowledge => "Memory, skills and routines",
            Self::Making => "Artifacts, lists and tasks",
            Self::Crew => "Nanos and groups",
            Self::Coding => "Coding and your own computers",
            Self::Sharing => "Sharing and guests",
            Self::Space => "The space and its people",
            Self::Settings => "Rules and settings",
            Self::Account => "Accounts and logging in",
            Self::Install => "This install",
        }
    }
}

/// Who let a nano do something, or didn't.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, Serialize, Deserialize, Enum)]
#[serde(rename_all = "snake_case")]
pub enum Decision {
    /// Its person said yes.
    Person,
    /// Something they set up before, such as a rule.
    Rule,
    /// The model that checks calls on Auto.
    Model,
    /// Nobody, because they chose Never ask.
    NeverAsk,
    /// Nobody, because it needs no yes.
    Free,
    /// Its person said no.
    PersonRefused,
    /// Something they blocked.
    RuleRefused,
    /// Nobody answered in time.
    Unanswered,
    /// Nanocrew, because it couldn't be done that way.
    Refused,
}

impl Decision {
    pub const ALL: [Self; 9] = [
        Self::Person,
        Self::Rule,
        Self::Model,
        Self::NeverAsk,
        Self::Free,
        Self::PersonRefused,
        Self::RuleRefused,
        Self::Unanswered,
        Self::Refused,
    ];

    pub const fn label(self) -> &'static str {
        match self {
            Self::Person => "Its person said yes",
            Self::Rule => "Allowed by a rule",
            Self::Model => "Allowed by the checking model",
            Self::NeverAsk => "Not asked, on Never ask",
            Self::Free => "Needed no yes",
            Self::PersonRefused => "Its person said no",
            Self::RuleRefused => "Blocked by a rule",
            Self::Unanswered => "Nobody answered",
            Self::Refused => "Nanocrew refused",
        }
    }

    pub const fn let_through(self) -> bool {
        matches!(
            self,
            Self::Person | Self::Rule | Self::Model | Self::NeverAsk | Self::Free
        )
    }
}

/// What kind of thing `AuditEntry::about_id` is the number of.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, Serialize, Deserialize, Enum)]
#[serde(rename_all = "snake_case")]
pub enum About {
    User,
    Guest,
    Nano,
    Group,
    Page,
    List,
    Routine,
    /// By the number people call it, which is the space's own.
    Task,
    Skill,
    Connection,
    ModelConnection,
    SavedLogin,
    PaymentCard,
    Workplace,
    OwnComputer,
}

/// How long entries are kept.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize, Enum)]
#[serde(rename_all = "snake_case")]
pub enum KeptFor {
    NinetyDays,
    #[default]
    OneYear,
    TwoYears,
    Forever,
}

impl KeptFor {
    pub const fn days(self) -> Option<i64> {
        match self {
            Self::NinetyDays => Some(90),
            Self::OneYear => Some(365),
            Self::TwoYears => Some(730),
            Self::Forever => None,
        }
    }

    pub const fn label(self) -> &'static str {
        match self {
            Self::NinetyDays => "90 days",
            Self::OneYear => "one year",
            Self::TwoYears => "two years",
            Self::Forever => "forever",
        }
    }
}

/// There's at most one, and none means nobody changed anything.
#[model]
pub struct AuditSetting {
    pub id: u64,
    pub kept_for: KeptFor,
    pub created_at: Timestamp,
    pub updated_at: Timestamp,
}

macro_rules! did {
    ($($name:ident: $area:ident, $words:literal;)*) => {
        /// What was done. A new one needs a test that causes it, in `tests/access.rs` or where
        /// `CAUSED_ELSEWHERE` there says.
        #[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, Serialize, Deserialize, Enum)]
        #[serde(rename_all = "snake_case")]
        pub enum Did {
            $($name,)*
        }

        impl Did {
            pub const ALL: &'static [Self] = &[$(Self::$name,)*];

            pub const fn area(self) -> Area {
                match self {
                    $(Self::$name => Area::$area,)*
                }
            }

            /// What comes after the name of whoever did it.
            pub const fn words(self) -> &'static str {
                match self {
                    $(Self::$name => $words,)*
                }
            }
        }
    };
}

did! {
    // A nano's own work. The tool says what it was, and which area that's in...
    UsedTool: Crew, "used a tool";

    Registered: Account, "made an account";
    LoggedIn: Account, "logged in";
    LoginFailed: Account, "had a failed login";
    LoggedOut: Account, "logged out";
    LoggedOutElsewhere: Account, "logged out everywhere else";
    PasswordChanged: Account, "changed their password";
    PasswordReset: Account, "got a new password from a command on the server";
    PasskeyAdded: Account, "added a passkey";
    PasskeyRemoved: Account, "removed a passkey";
    SsoConnected: Account, "connected their account for single sign-on";
    SsoDisconnected: Account, "disconnected their account for single sign-on";
    SsoEnded: Account, "disconnected someone’s account for single sign-on";

    SpaceMade: Space, "made the space";
    SpaceRenamed: Space, "renamed the space";
    SpaceDeleted: Install, "deleted a space";
    InviteMade: Space, "made an invite to the space";
    InviteCancelled: Space, "cancelled an invite to the space";
    Joined: Space, "joined the space";
    Left: Space, "left the space";
    MemberRemoved: Space, "removed someone from the space";
    OwnerMade: Space, "made someone an owner of the space";

    NanoHired: Crew, "hired a nano";
    NanoChanged: Crew, "changed a nano";
    NanoArchived: Crew, "archived a nano";
    NanoRestored: Crew, "restored a nano";
    NanoExported: Crew, "saved a nano as a file";
    NanoDeleted: Crew, "deleted a nano";
    Imported: Crew, "imported from another app";
    GroupMade: Crew, "made a group";
    GroupChanged: Crew, "changed a group";
    GroupDeleted: Crew, "deleted a group";

    ComputerReset: Computer, "reset a nano’s computer";
    FileAdded: Computer, "put a file on a nano’s computer";
    FileDeleted: Computer, "deleted a file on a nano’s computer";
    TerminalOpened: Computer, "opened the terminal of a nano’s computer";
    TailnetJoined: Computer, "connected a nano’s computer to their own network";
    TailnetLeft: Computer, "disconnected a nano’s computer from someone’s own network";
    FilesBrought: Computer, "brought a nano’s old files to its computer";

    RoutineMade: Knowledge, "made a routine";
    RoutineChanged: Knowledge, "changed a routine";
    RoutineDeleted: Knowledge, "deleted a routine";
    RoutineTakenOver: Knowledge, "took over a routine";
    RoutineApproved: Knowledge, "said that a routine looks right";
    WebhookMade: Knowledge, "made a webhook for a routine";
    WebhookRemoved: Knowledge, "removed the webhook of a routine";
    GithubConnected: Knowledge, "connected a routine to GitHub";
    GithubDisconnected: Knowledge, "disconnected a routine from GitHub";
    MemoryAdded: Knowledge, "added a memory";
    MemoryChanged: Knowledge, "changed a memory";
    MemoryDeleted: Knowledge, "deleted a memory";
    MemoriesRestored: Knowledge, "brought back memories from before they were tidied";
    SkillAdded: Knowledge, "added a skill";
    SkillChanged: Knowledge, "changed a skill";
    SkillApproved: Knowledge, "said that a skill looks right";
    SkillDeleted: Knowledge, "deleted a skill";

    ArtifactRenamed: Making, "renamed an artifact";
    ArtifactDeleted: Making, "deleted an artifact";
    DataCleared: Making, "deleted what an artifact remembered for everyone";
    ListDeleted: Making, "deleted a list";
    ListExported: Making, "downloaded a list";
    RecordsImported: Making, "added a file’s records to a list";
    ImportUndone: Making, "took a file’s records out of a list again";

    LinkShared: Sharing, "shared an artifact with a public link";
    LinkEnded: Sharing, "ended the public link of an artifact";
    GuestLinkMade: Sharing, "made a link for guests of an artifact";
    GuestLinkEnded: Sharing, "ended a link for guests of an artifact";
    GuestLimitChanged: Sharing, "changed how often guests of an artifact may write";
    GuestJoined: Sharing, "joined an artifact";
    GuestLeft: Sharing, "left an artifact";
    GuestRoleChanged: Sharing, "changed what a guest may do";
    GuestRemoved: Sharing, "removed a guest from an artifact";
    ArtifactOpened: Sharing, "changed what another nano may do with an artifact";

    AppConnected: Apps, "connected an app";
    AppChanged: Apps, "changed a connected app";
    AppSignedIn: Apps, "signed in to a connected app again";
    AppToolsRuled: Apps, "said what tools of a connected app may do";
    AppDisconnected: Apps, "disconnected an app";
    AppRegistered: Apps, "saved the details of an app they registered";
    AppRegistrationRemoved: Apps, "removed the details of an app they registered";
    HistoryStarted: Apps, "turned on work history";
    HistoryChanged: Apps, "changed work history";
    HistoryEnded: Apps, "turned off work history";

    ChatLinked: Talk, "linked a chat app, a number or an address of theirs";
    ChatSwitched: Talk, "chose which nano answers in a chat app";
    ChatUnlinked: Talk, "unlinked a chat app, a number or an address of theirs";
    MailPassedOn: Talk, "passed a waiting mail on to a nano";
    MailDiscarded: Talk, "discarded a waiting mail";

    LoginSaved: Money, "saved a login in the keychain";
    LoginChanged: Money, "changed a login in the keychain";
    LoginDeleted: Money, "deleted a login from the keychain";
    LoginGiven: Money, "gave a nano a login";
    CardSaved: Money, "saved a payment card";
    CardChanged: Money, "changed a payment card";
    CardDeleted: Money, "deleted a payment card";

    WorkplaceAdded: Coding, "added a code workplace";
    WorkplaceChanged: Coding, "changed a code workplace";
    WorkplaceDeleted: Coding, "deleted a code workplace";
    CodingTerminalOpened: Coding, "opened the terminal of their coding computer";
    CodingComputerDeleted: Coding, "deleted their coding computer";
    OwnComputerConnected: Coding, "connected a computer of their own";
    OwnComputerChanged: Coding, "changed what a computer of their own is for";
    OwnComputerRemoved: Coding, "disconnected a computer of their own";

    ModeChanged: Settings, "changed when nanos ask them";
    RuleMade: Settings, "made a rule";
    RuleChanged: Settings, "changed a rule";
    RuleDeleted: Settings, "deleted a rule";
    ModelConnected: Settings, "connected a model provider";
    ModelConnectionChanged: Settings, "changed a model provider";
    ModelDisconnected: Settings, "disconnected a model provider";
    ModelPicked: Settings, "chose a model";
    LimitChanged: Settings, "changed a spending limit";
    Paused: Settings, "paused their nanos";
    Resumed: Settings, "let their nanos go on";
    SettingChanged: Settings, "changed a setting";
    LogDownloaded: Settings, "downloaded this log";

    PlaceChosen: Install, "chose where computers run";
    PlaceConnected: Install, "saved the key of a place for computers";
    PlaceDisconnected: Install, "removed the key of a place for computers";
    PlaceCleared: Install, "deleted the computers that are left at a place";
    PlaceFilesBrought: Install, "brought the files of all nanos from another place";
    BackupMade: Install, "made a backup";
    BackupDeleted: Install, "deleted a backup";
    BackupDownloaded: Install, "downloaded a backup";
    BackupsPlanned: Install, "changed when backups are made";
    BackupRestored: Install, "restored a backup with a command on the server";
    SsoSetUp: Install, "set up single sign-on";
    SsoTurnedOff: Install, "turned off single sign-on";
    SsoRequired: Install, "made everyone log in with single sign-on";
    SsoNotRequired: Install, "let people log in without single sign-on again";
    ServiceSetUp: Install, "set up a service for everyone";
    ServiceRemoved: Install, "removed a service for everyone";
    InstallChanged: Install, "changed a setting for everyone";
    InstallLogDownloaded: Install, "downloaded the log of this install";
    KeptForChanged: Install, "changed how long this log is kept";
}
