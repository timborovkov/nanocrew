import type { Kind } from '@/lib/artifacts';
import type { CodingAgent } from '@/lib/coding';
import type { ScreenKind } from '@/lib/screen';
import type { AskedPayment } from '@/lib/payments';
import type { Setup } from '@/lib/setup';

/** What the server shares with every signed-in page. */
export interface SharedProps {
    [key: string]: unknown;
    appName: string;
    /** Missing on a page that's the same for everyone. */
    userId?: number | null;
    userName: string | null;
    /** The one on screen. */
    space: Space;
    /** All the ones they're in. */
    spaces: Space[];
    crew: Member[];
    groups: ListedGroup[];
    /** The artifacts they pinned in this space. */
    pinnedPages: PinnedPage[];
    archived: Archived[];
    /** Whether people can open more chats with one nano. */
    moreChats?: boolean;
    /** How many cards wait for them, in all their spaces. */
    toApprove: number;
    mainModel: MainModel | null;
    voice: Voice | null;
    /** Empty until the browser has said where they are. */
    timezone: string | null;
    /** Whether they may change what counts for everyone, like where computers run. */
    runsInstall: boolean;
    /** Set until whoever runs the install has put away the notice about usage reports. */
    telemetryNotice?: { was_shown: boolean } | null;
    /** What keeps all their nanos from working. */
    onHold?: 'paused' | 'spent' | null;
    /** The settings pages where a key or sign-in has to be replaced. */
    toReplace?: string[];
    /** What's left to set up. Missing on a page that's the same for everyone. */
    setup?: Setup | null;
    /** Whether a nano ever answered them. */
    wasAnswered?: boolean;
}

/** What someone's nanos may spend, in dollars. */
export interface Spending {
    limit: number | null;
    /** What they spent this month, as far as it's known. */
    spent: number;
    paused: boolean;
}

/** How someone wants to speak to their nanos. */
export interface Voice {
    listens: 'model' | 'browser' | 'off';
    /** The model that listens. Empty if nothing connected can, and then it's up to their browser. */
    listener: VoiceModel | null;
    /** The model they picked, if its connection is gone. Nothing else listens until they pick again. */
    gone: string | null;
    /** Whether they know that their voice goes there. */
    told: boolean;
    sends_at_once: boolean;
    aloud: Aloud;
    live: Live;
}

/** The model that listens and speaks at the same time in a voice chat, if they picked one. */
export interface Live {
    model: LiveModel | null;
    /** The one they picked, if its connection is gone. */
    gone: string | null;
    /** Whether they know where their voice goes with it. */
    told: boolean;
}

export interface LiveModel {
    /** Changes when their voice would go somewhere else. */
    id: string;
    /** The provider's name. */
    label: string;
    model: string;
    name: string;
    connection_id: number;
}

/** How someone hears what their nanos write. */
export interface Aloud {
    speaks: 'model' | 'device' | 'off';
    /** The model that speaks. Empty if nothing connected can, and then it's up to their device. */
    speaker: VoiceModel | null;
    /** The model they picked, if its connection is gone. Nothing else speaks until they pick again. */
    gone: string | null;
    /** Whether they know that the text goes there. */
    told: boolean;
    /** The voice they picked for that model. */
    voice: string | null;
    /** The voice it has if they picked none. */
    usual_voice: string | null;
    /** One of the device's own, by its name. */
    device_voice: string | null;
}

/** A model that listens or speaks, and who gets the sound or the text for it. */
export interface VoiceModel {
    /** Changes when that would go somewhere else. */
    id: string;
    provider: Provider;
    /** The provider's name, or the host of their own server. */
    label: string;
    /** Whether that's a host nobody here knows anything about. */
    is_elsewhere: boolean;
    model: string;
    name: string;
    /** Empty for the server's own key. */
    connection_id: number | null;
    /** Whether they picked it. */
    picked: boolean;
}

/** Someone's own login at the provider this install uses. */
export interface SsoCard {
    name: string;
    /** Whether it's the only way in. */
    required: boolean;
    connected: boolean;
    /** What the provider calls them. */
    email: string | null;
}

/** What pages for guests know about single sign-on. */
export interface SsoOffer {
    name: string;
    required: boolean;
}

export type Place = 'local' | 'railway' | 'e2b' | 'daytona';

/** Everything the backups page shows. */
export interface BackupsCard {
    schedule: BackupSchedule;
    /** How the last attempt went, but not one that's still going. */
    last: {
        automatic: boolean;
        worked: boolean;
        problem: string | null;
        /** What isn't in it that you may expect. */
        notes: string[];
        at: string;
    } | null;
    making: (BackupStep & { bytes: number }) | null;
    /** The newest first. */
    saved: SavedBackup[];
    free_bytes: number | null;
    /** Why they can't be listed. */
    problem: string | null;
    /** The place nanos' files are in, if backups can't reach it. */
    files_at: string | null;
}

interface BackupSchedule {
    enabled: boolean;
    /** From 1 for Monday to 7 for Sunday. */
    days: number[];
    time: string;
    /** How many automatic ones stay. */
    keep: number;
    next_run_at: string | null;
}

export type BackupStep =
    { step: 'database' | 'uploads' | 'checking' } | { step: 'nanos'; number: number; of: number };

export interface SavedBackup {
    name: string;
    bytes: number;
    made_at: string;
    /** A schedule made it, here or in the install this one was restored from. */
    automatic: boolean;
    /** It's deleted by itself once enough newer ones are there. */
    expires: boolean;
    /** Why it isn't, though it's old enough. */
    kept: string | null;
    workspaces: boolean;
}

/** Somewhere nanos' computers can be. */
export interface PlaceCard {
    place: Place;
    name: string;
    /** Nanos have their computers here now. */
    chosen: boolean;
    needs_key: boolean;
    key:
        | { from: 'none' | 'server' }
        | {
              from: 'settings';
              hint: string | null;
              /** The server’s own key opens the same account. */
              also_server: boolean;
          };
    /** Its provider still has work to do before it can be used. */
    setting_up: boolean;
    /** Why it can't be used, unless it only needs a key. */
    problem: string | null;
    /** How many were made here and not removed. */
    computers: number;
    /** How many nanos' files from here were brought over, unless nanos use these computers now. */
    files: FilesProgress | null;
    /** How many of those belong to other people. */
    others: number;
}

interface FilesProgress {
    waiting: number;
    moving: number;
    done: number;
    /** There wasn't even a computer any more. */
    gone: number;
    problem: string | null;
}

/** A space, and what someone is in it. */
export interface Space {
    id: number;
    name: string;
    role: 'owner' | 'member';
}

/** Someone in a space. */
export interface SpacePerson {
    id: number;
    name: string;
    /** Only for owners. */
    email: string | null;
    role: Space['role'];
    is_you: boolean;
    joined_at: string;
}

/** A link that nobody used yet. The link itself can't be shown again. */
export interface OpenInvite {
    id: number;
    inviter: string;
    email: string | null;
    created_at: string;
    expires_at: string;
}

/** A nano to choose, from any of someone's spaces. */
export interface Pickable {
    id: number;
    name: string;
    space_id: number;
}

export type ApprovalMode = 'ask' | 'auto' | 'never';

export type Notify = 'everything' | 'questions' | 'nothing';

/** What a rule is about: a tool by its name, or a site. */
export interface RuleTarget {
    kind: 'tool' | 'site';
    value: string;
}

export interface Rule extends RuleTarget {
    id: number;
    effect: 'allow' | 'ask' | 'block';
}

/** What “Always allow” would save: a rule, the own rule of a connected tool, named as in the call, or that a login doesn’t ask. */
export type Offer =
    RuleTarget | { kind: 'connected'; value: string } | { kind: 'login'; value: string };

/** One call its owner has to answer. */
export interface Question {
    id: string;
    tool: string;
    arguments: Record<string, unknown>;
    /** Which of those are texts that its owner may change before they say yes. */
    editable?: string[];
    reason: string | null;
    /** What it asks of an API, as in `DELETE /pets/7`. */
    request?: string | null;
    /** The memory entry it changes, as the nano saw it. */
    entry: MemoryEntry | null;
    /** The skill it changes, as the nano loaded it. */
    skill?: SkillBefore | null;
    /** What the artifact is called that it changes. */
    artifact?: string | null;
    /** What it would do to a list. */
    list?: ListChange | null;
    /** What it would do to another nano. */
    nano?: NanoChange | null;
    /** The login it signs in with. When it asks for one, only its site. */
    login?: { site: string; username: string } | null;
    /** What it wants to pay. */
    payment?: AskedPayment | null;
    /** The mail it would send from its own address, if the call doesn't say all about that. */
    mail?: {
        to: string[];
        cc: string[];
        subject: string;
        files: { path: string; size: number }[];
    } | null;
    /** What its server wants to know before it goes on. The words are the server's. */
    inquiry?: InquiryForm[] | null;
    /** Where it has a coding agent work. */
    workplace?: {
        agent: CodingAgent;
        repository: string;
        branch: string | null;
        session: string | null;
    } | null;
    /** The computer of its owner's own that it would run a command on. */
    computer?: { name: string; system: string; runs_as: string } | null;
    /** Its owner's other logins for the site it wants one for. */
    other_logins?: OtherLogin[];
    /** Whether it can't go ahead, whatever the answer is, because its tool changed or is gone. */
    outdated: boolean;
    /** Whether it uses a service for another nano that can't use it itself. */
    lent: boolean;
}

/** One thing a connected server asks. A stranger wrote every text in it. */
export interface InquiryForm {
    key: string;
    message: string;
    fields: InquiryField[];
}

export type InquiryField = {
    name: string;
    label: string;
    hint: string | null;
    required: boolean;
} & (
    | { kind: 'one' | 'several'; options: { value: string; label: string }[] }
    | { kind: 'yes_no' }
    | { kind: 'number'; whole: boolean; min: number | null; max: number | null }
    | { kind: 'text'; min: number | null; max: number | null }
);

export interface OtherLogin {
    id: number;
    username: string;
}

/** What a call would do to another nano. A nano wrote what comes after, and maybe what's there now. */
export interface NanoChange {
    /** Empty for a new one. */
    nano: number | null;
    name: string;
    parts: {
        what:
            | 'name'
            | 'role'
            | 'instructions'
            | 'introduction'
            | 'color'
            | 'picture'
            | 'model'
            | 'effort';
        before: string | null;
        after: string;
    }[];
}

/** What a call would do to a list, in words. Others may have written much of it. */
export interface ListChange {
    title: string;
    /** Which records, and what those say now. Empty if the call says it all. */
    what: string;
    /** What else a yes covers, if it covers more than this call. */
    covers: string | null;
    list: number;
}

interface MemoryEntry {
    id: number;
    text: string;
    shared: boolean;
}

export interface SkillBefore {
    name: string;
    description: string;
    steps: string;
    /** Whether all your nanos have it. */
    shared: boolean;
    /** The names of the other nanos that have it, when it's only for some. */
    also?: string[];
}

export type Status = 'ready' | 'working' | 'waiting' | 'takeover';

/** How a nano looks. */
export interface Look {
    /** Like `#3aa58c`. */
    color: string;
    /** Which pattern its face is, while it has no picture. */
    glyph: number;
    /** The name of a drawn one, or the key of one someone gave it. */
    picture: string | null;
}

/** One nano in the sidebar. */
export interface Member extends Look {
    id: number;
    name: string;
    role: string;
    status: Status;
    preview: string;
    at: string | null;
    /** When something last happened in it, or when it was made. */
    used_at: string;
    /** Where it is among what someone pinned, or null if they didn’t. */
    pinned: number | null;
    /** Whether something was finished there that they haven’t looked at yet. */
    unread: boolean;
    /** The chats people opened beside its main one. */
    chats: SideChat[];
}

/** One of a nano's other chats in the sidebar. */
export interface SideChat {
    id: number;
    /** Empty until someone writes there. */
    title: string;
    status: Status;
    unread: boolean;
    /** Whether you opened it. */
    is_own: boolean;
    /** Who did, if that's someone else who's still in the space. */
    opened_by: string | null;
    /** When someone last wrote there, or null if nobody has. */
    used_at: string | null;
}

/** What the page of one knows about it. */
export interface OpenedSideChat extends Pick<SideChat, 'id' | 'title' | 'is_own' | 'opened_by'> {
    may_delete: boolean;
}

/** The parts of a nano that say who it is. */
export type Face = Pick<Member, 'id' | 'name' | keyof Look>;

/** One group in the sidebar. */
export interface ListedGroup {
    id: number;
    name: string;
    members: Face[];
    /** Whether anyone is at work, also while someone else waits for you. */
    working: boolean;
    status: Status;
    preview: string;
    at: string | null;
    /** When something last happened in it, or when it was made. */
    used_at: string;
    /** Where it is among what someone pinned, or null if they didn’t. */
    pinned: number | null;
    /** Whether something was finished there that they haven’t looked at yet. */
    unread: boolean;
}

/** An artifact that someone keeps in the sidebar. */
export interface PinnedPage {
    id: number;
    title: string;
    kind: Kind;
    /** What the nano is called that made it. */
    nano: string;
    /** Where its icon is, without the size at the end. */
    icon: string;
    /** Where it is among what they pinned. */
    pinned: number;
}

/** One nano set aside. */
export type Archived = Face;

/** Ignored, kept for it to read, or it gets to work on it too. */
export type FromOthers = 'ignored' | 'kept' | 'wakes';

interface NanoMail {
    address: string;
    mode: FromOthers;
    /** Who else has it on. */
    holder: string | null;
    problem: string | null;
}

export interface Nano extends Look {
    id: number;
    name: string;
    role: string;
    /** Its instructions. */
    job: string;
    /** How other nanos see it, in one line. */
    introduction: string;
    /** The nano that wrote some of those texts, until a person says they look right. */
    written_by_nano: string | null;
    /** Stands for those texts as they are. */
    text_version: string;
    /** Whether it can make other nanos and change them. */
    manages: boolean;
    /** What becomes of mail that anyone sends it, or null without a mailbox. */
    mail: NanoMail | null;
    /** When it asks first, or null to follow the account. */
    approval_mode: ApprovalMode | null;
    /** What you hear while you're not looking. */
    notify: Notify;
    archived_at: string | null;
    model_connection_id: number | null;
    model_name: string | null;
    /** How much it thinks, or null to follow the account. */
    effort: Effort | null;
    /** What reads its answers to you, or null for the voice you picked for every nano. */
    voice: string | null;
    /** What has that voice: a model, or `device`. */
    voice_model: string | null;
    /** Whether that happens by itself, while its chat is open. */
    reads_aloud: boolean;
    /** What it may spend for you in a month, in dollars. */
    spending_limit: number | null;
}

export interface Memory {
    id: number;
    text: string;
    by_owner: boolean;
    /** Whether a nano saved it after reading something from outside, and nobody checked it. */
    unchecked: boolean;
    /** Who wrote it, or for whom a nano did, if that's someone else. */
    writer: string | null;
    author_id: number | null;
    updated_at: string;
}

/** One change of a tidying, and why the model made it. */
export interface Tidied {
    why: string;
    before: { id: number; text: string }[];
    /** What one memory says now instead of those, or nothing if they went. */
    after: string | null;
}

/** One time that a model went through what a nano remembers. */
export interface Tidying {
    id: number;
    at: string;
    /** For whom, if that's someone else. */
    person: string | null;
    /** Whether it was about memories that nobody had checked. */
    unchecked: boolean;
    changes: Tidied[];
    /** How long what was there before can come back. */
    until: string;
    restored_at: string | null;
    /** How many had changed since, and stayed beside what came back. */
    stayed: number;
}

/** How much a model thinks before it answers. */
export type Effort = 'low' | 'medium' | 'high';

/** The model nanos use when they don't have their own. */
export interface MainModel {
    /** Empty while it's the one from the server's `.env`. */
    connection_id: number | null;
    name: string | null;
    /** The one from the server's `.env`, if it can be used. */
    server: string | null;
    /** Whether the server has one that only others may use. */
    server_is_closed: boolean;
    /** How much their nanos think, or null to leave it to the model. */
    effort: Effort | null;
}

export type Provider =
    'anthropic' | 'open_ai' | 'chat_gpt' | 'open_router' | 'gemini' | 'xai' | 'compatible';

/** The model that makes pictures. */
export interface PictureModel {
    /** Empty if that connection is gone. */
    connection_id: number | null;
    name: string;
    /** What a ChatGPT plan still needs for it: computers with internet access, or a sign-in to Codex. */
    need: 'internet' | 'sign_in' | null;
}

/** When a key ends, if that's known. */
export interface End {
    /** A day, such as `2027-03-01`. */
    on: string;
    /** Whether they typed it, rather than the service saying so. */
    typed: boolean;
    soon: boolean;
}

/** A provider someone connected. Its key stays on the server. */
export interface Connection {
    id: number;
    provider: Provider;
    label: string;
    address: string | null;
    has_key: boolean;
    /** Whether the key was seen to work. */
    checked: boolean;
    /** The end of the key, or the email of a ChatGPT account. */
    key_hint: string | null;
    /** Whether the provider stopped taking the key, so nothing uses it. */
    ended: boolean;
    /** Whether it failed a few times in a row. */
    failing: boolean;
    end: End | null;
}

/** The models one connection offers. */
export interface ModelGroup {
    connection_id: number;
    label: string;
    models: { id: string; name: string }[];
}

/** A file sent with a message. */
export interface SentFile {
    id: number;
    name: string;
    size: number;
    image: boolean;
    /** Where to get it. Null once the server no longer keeps it. */
    href: string | null;
}

/** A file that's open beside the chat it's in. */
export interface OpenedFile extends SentFile {
    /** What it is, going by its name and what's in it. */
    kind: 'image' | 'document' | 'html' | 'drawing' | 'pdf' | 'text' | 'other';
    text: string;
    /** Whether that's only the start of it. */
    is_cut: boolean;
    /** How wide each page of a PDF is for its height. Empty if they can't be drawn. */
    pages: number[];
    /** Whether it has more than those. */
    has_more_pages: boolean;
    /** Whether it's HTML that uses a library or a font this install doesn't load. */
    misses_libraries: boolean;
}

/** A message that was answered, as it shows above the answer. */
export interface Quote {
    key: string;
    /** Where the answer to it begins in the text. It goes on until the next one's. */
    at: number;
    /** Null once it's gone. */
    original: {
        by: Said['by'];
        /** Someone else, or a nano in a group. */
        writer: string | null;
        forwarded: boolean;
        text: string;
        /** Whether that's only what the answer is about. */
        is_part: boolean;
    } | null;
}

export interface Said {
    kind: 'said';
    key: string;
    by: 'user' | 'assistant';
    /** Who wrote it, if that's someone else. */
    writer?: string | null;
    text: string;
    trigger:
        | 'message'
        | 'mail'
        | 'inbox'
        | 'sms'
        | 'artifact'
        | 'recovery'
        | 'group'
        | 'mention'
        | 'request'
        | 'answer'
        | 'routine'
        | 'subagent'
        | 'report'
        | 'goal'
        | 'meeting'
        | 'call'
        | 'command'
        | 'learning'
        | 'work_report';
    /** The exchange with another nano that this is part of. */
    exchange_id?: number | null;
    /** The routine it belongs to. */
    routine?: string | null;
    /** The skill its owner picked for it. */
    skill?: string | null;
    /** Someone else wrote it, and its owner passed it on. */
    forwarded?: boolean;
    /** The option of the nano's question they clicked to send this. `text` is empty then. */
    picked?: string | null;
    files: SentFile[];
    /** The messages this one answers. */
    replies: Quote[];
    /** When it was saved. A reply that's still being written has no time yet. */
    at?: string;
}

export interface ToolUse {
    key: string;
    /** The run it belongs to. */
    run_id: number | null;
    id: string;
    tool: string;
    arguments: Record<string, unknown>;
    output: ToolOutput | null;
    failed: boolean;
    denied: boolean;
    /** Whether it was for someone else, so what it says isn't here. */
    private?: boolean;
    /** An app that this other person can connect. */
    offered?: { name: string; person: string };
    /** How the question it asked stands. Only whoever was asked gets it. */
    question?: AskedQuestion;
}

export interface AskedQuestion {
    id: number;
    status: 'open' | 'answered' | 'passed_over' | 'replaced';
    /** Which option they clicked, counted from zero. */
    picked: number | null;
}

interface ToolOutput {
    kind: string;
    value: unknown;
}

/** Older runs of a routine that the chat leaves out. */
export interface HiddenRuns {
    kind: 'hidden';
    key: string;
    routine: string;
    runs: number;
}

export type Entry = Said | ({ kind: 'used' } & ToolUse) | HiddenRuns;

/** What a nano has done in its current step, before it's saved. */
export interface Draft {
    version: number;
    run_id: number | null;
    text: string;
    tools: ToolUse[];
}

/** One nano asking another for something, and what came back. */
export interface Exchange {
    id: number;
    asker_id: number | null;
    asker_name: string;
    asked_id: number | null;
    asked_name: string;
    status: 'open' | 'answered' | 'failed' | 'stopped';
    /** Whether an answer comes back. */
    awaits_answer: boolean;
    request: string;
    answer: string | null;
    /** Why it failed, which the nano that asked isn't told. */
    problem: string | null;
    /** What went along with the request, and what came back. */
    files: SentFile[];
    answer_files: SentFile[];
}

/** A copy of a nano that works on one task by itself. */
export type SubagentKind = 'general' | 'coding' | 'writing' | 'review';

export interface Subagent {
    id: number;
    nano_id: number;
    /** The run that started it, and the call. */
    run_id: number | null;
    call_id: string;
    name: string;
    kind: SubagentKind;
    /** The model that did it, if it's theirs and made for a certain kind of work. */
    model: string | null;
    task: string;
    state: 'in_line' | 'working' | 'done' | 'unfinished' | 'failed' | 'stopped';
    result: string | null;
    error: string | null;
    /** Whether it works for whoever is looking, so they can stop it. */
    is_own: boolean;
    /** What it's doing right now, if it's theirs. */
    now: ToolUse | null;
    /** How long it has worked so far. */
    worked_ms: number;
}

/** One with all it did, for the panel beside a chat. */
export interface OpenedSubagent extends Subagent {
    /** Empty if it isn't theirs, or once its steps are deleted. */
    entries: Entry[];
    runs: Record<string, Work>;
    draft: Draft;
    /** Why its steps aren't there: they were too old, or it's from before they were kept. */
    gone: 'deleted' | 'never_saved' | null;
    /** Whether you can watch it use a desktop of its own now. */
    on_desktop: boolean;
}

/** Something a coding agent said or did. What it was `told` came from its nano. */
export interface CodingStep {
    kind: 'told' | 'said' | 'ran' | 'changed' | 'read' | 'searched' | 'looked_up' | 'used';
    /** From outside, like all an agent says. */
    text: string;
}

/** What a coding agent does for a nano of yours. Others in the space don't get these. */
export interface CodingSession {
    id: number;
    /** The run that sent it off last, and the call. */
    run_id: number | null;
    call_id: string;
    /** What the nano calls it. */
    name: string;
    agent: CodingAgent;
    /** The code workplace it's in, and what that's on GitHub, such as `mara/shop`. */
    workplace: string;
    repository: string;
    /** `in_line` starts by itself once there's room. `over` is from before anyone kept how it went. */
    state: 'in_line' | 'working' | 'done' | 'unfinished' | 'failed' | 'stopped' | 'over';
    /** What this agent can do, so the page offers nothing else. */
    can: { steps: boolean; follow_up: boolean; stop: boolean };
    /** What it's doing right now, if it says so. */
    now: CodingStep | null;
    /** How long it has worked so far. */
    worked_ms: number;
    /** The pull request that came of it. */
    pull: { id: number; number: number } | null;
}

/** One with all it did, for the panel beside a chat. */
export interface OpenedCoding extends CodingSession {
    /** Empty from before it was kept. */
    task: string;
    /** Oldest first, with what it said at the end. */
    steps: (CodingStep & { id: number })[];
    /** Whether they were too old to keep. */
    is_forgotten: boolean;
    error: string | null;
    pull_request: PullRequest | null;
}

export interface Teamwork {
    exchanges: Exchange[];
    /** The names of the nanos that were asked and haven't answered. */
    waiting_for: string[];
    /** Whether any of that is for you, so you can stop it. */
    is_own: boolean;
    /** A nano in another chat that needs an OK before this can go on. */
    stuck: { nano_id: number; name: string; href: string } | null;
}

/** Who a nano works for, when another one asked it. */
export interface Errand {
    /** The nano that asked first. */
    from: string;
    /** The nano that passed it on, if that's another one. */
    through: string | null;
    group: string | null;
}

/** The calls of one step that wait for one answer. */
export interface Card {
    /** The message they're in. */
    message_id: number;
    /** Who has to answer, if that's someone else. What they're asked isn't here then. */
    person: string | null;
    questions: Question[];
    /** What “Always allow” would save. Null when these can only be allowed once. */
    offer: Offer | null;
    /** Who the work is for, when that's another nano. */
    errand: Errand | null;
}

/** How one piece of work went. */
export interface Work {
    status: 'queued' | 'running' | 'waiting' | 'steered' | 'completed' | 'failed' | 'stopped';
    /** Without the time it waited for an answer. */
    worked_ms: number;
    /** Whether the nano may leave a group's message to the others. */
    may_pass: boolean;
}

/** Part of a chat that `Chat` leaves out, around one message. */
export interface Earlier<One extends Entry = Entry> {
    entries: One[];
    runs: Record<string, Work>;
    /** The key of the entry it comes before. */
    before: string | null;
    /** Whether messages between this part and what's around it are missing. */
    gap_before: boolean;
    gap_after: boolean;
    pulls: PullRequest[];
    /** What nanos asked each other in it. */
    exchanges: Exchange[];
}

/** A message that gets a turn of its own once the work before it is done. */
export interface QueuedMessage {
    id: number;
    text: string;
    files: { name: string; size: number }[];
    replies: Quote[];
}

/** What whoever is looking has queued in one chat, in the order it goes. */
export interface Queue {
    /** Whether something is going on that a message could wait for. */
    is_busy: boolean;
    /** The nano that needs their answer, if that's all a message waits for. */
    asker: string | null;
    /** Why nothing goes until they say so. */
    paused: 'stopped' | 'failed' | null;
    /** Why the message whose turn it was couldn't go. */
    problem: string | null;
    messages: QueuedMessage[];
}

/** What a nano keeps at until it's done. */
export interface Goal {
    id: number;
    text: string;
    status: 'active' | 'needs_you' | 'paused';
    /** What it waits for or needs. */
    note: string | null;
    wakes_at: string | null;
    created_at: string;
    /** What the nano used since then, in dollars. Null if there are no prices. */
    cost: number | null;
}

/** A meeting that a nano is in, or still has to write up. */
export interface Meeting {
    id: number;
    platform: string;
    status: 'joining' | 'waiting' | 'listening' | 'leaving' | 'writing_up';
    /** When it was let in. */
    joined_at: string | null;
    created_at: string;
}

/** A phone call that a nano is on. */
export interface PhoneCall {
    id: number;
    who: string;
    number: string;
    status: 'ringing' | 'talking' | 'on_hold';
    /** What it needs to know from its owner. */
    question: string | null;
    said: CallLine[];
    answered_at: string | null;
}

export interface CallLine {
    /** A note is something that happened, in our words. */
    speaker: 'nano' | 'them' | 'owner' | 'note';
    text: string;
    /** Whether the other side may not have heard all of it. */
    cut_off?: boolean;
}

export interface Chat {
    entries: Entry[];
    /** How the runs behind the entries went, by their ID. */
    runs: Record<string, Work>;
    /** What waits for an answer, oldest first. The nano may have moved on to something else. */
    cards: Card[];
    teamwork: Teamwork;
    /** The ones that calls in it started, and all that are still at work. */
    subagents: Subagent[];
    pulls: PullRequest[];
    /** What a nano writes when it has nothing to say. */
    pass: string;
    queued: {
        id: number;
        key: string;
        /** Who wrote it, if that's someone else. */
        writer: string | null;
        text: string;
        trigger: Said['trigger'];
        /** The option they clicked to send it. */
        picked: string | null;
        files: SentFile[];
        replies: Quote[];
    }[];
    draft: Draft;
    working: boolean;
    /** Whether its computer is starting, which can take minutes. */
    starting_computer: boolean;
    error: string | null;
    /** Something to know about the latest run, though it did not fail. */
    note: string | null;
    queue: Queue;
    goal: Goal | null;
    /** Only what whoever is looking sent it to. */
    meetings: Meeting[];
    calls: PhoneCall[];
    commands: AwaitedCommand[];
    /** What its coding agents did for you, and are at. */
    coding: CodingSession[];
}

/** A pull request that has its card in a chat. Someone else may have written its title. */
export interface PullRequest {
    id: number;
    run_id: number | null;
    /** The call that showed it. None if a coding agent opened it. */
    call_id: string | null;
    address: string;
    repository: string;
    number: number;
    title: string;
    /** None if nobody could look at it, or it isn't on GitHub. */
    state: 'draft' | 'open' | 'merged' | 'closed' | null;
    checks: 'passed' | 'running' | 'failed' | null;
    review: 'approved' | 'changes_requested' | null;
    conflicts: boolean;
    additions: number;
    deletions: number;
    files: number;
    /** The commit it's at. */
    head: string | null;
    branch: string;
    into_branch: string;
    on_github: boolean;
}

/** What a pull request changes. See `useChanges`. */
export type Changes =
    | { kind: 'trouble'; problem: string }
    | { kind: 'too_big' }
    | { kind: 'files'; head: string | null; files: ChangedFile[]; left_out: number };

export interface ChangedFile {
    path: string;
    /** What it was called, if that changed. */
    before: string | null;
    status: string;
    additions: number;
    deletions: number;
    /** Its changed lines, as in a patch. */
    lines: string | null;
    /** Whether it has some that aren't here. */
    is_big: boolean;
    address: string;
}

/** A command that a nano ended its turn for. */
export interface AwaitedCommand {
    key: string;
    what: string;
    /** The computer of its owner's own that it runs on. */
    computer: string | null;
}

export interface Group {
    id: number;
    name: string;
}

/** One thing in a group's chat, and whose it is. */
export type Line = Entry & {
    nano_id: number | null;
    /** Empty for a person. */
    author: string | null;
    /** Who a person's message went to, or who a nano gave a turn by naming it. */
    recipients: number[];
    /** Whether a person's message was only for the other people. */
    for_people?: boolean;
};

/** One nano in a group, and what it's doing there. */
export interface Seated extends Face {
    archived: boolean;
    working: boolean;
    starting_computer: boolean;
    draft: Draft;
    cards: Card[];
    error: string | null;
    /** Something to know about its latest run here, though it did not fail. */
    note: string | null;
}

export interface GroupChat {
    lines: Line[];
    runs: Record<string, Work>;
    members: Seated[];
    teamwork: Teamwork;
    subagents: Subagent[];
    pulls: PullRequest[];
    /** The nano whose question the next message answers. */
    asking: number | null;
    quiet: boolean;
    pass: string;
    queue: Queue;
}

export type ServerSignIn = 'none' | 'token' | 'header' | 'oauth';

/** An MCP server someone connected. Its secrets stay on the server. */
export interface Server {
    id: number;
    /** An `api` has a description that its tools come from. */
    kind: 'mcp' | 'api';
    /** Where an API is described, if that wasn't pasted. */
    description_address: string | null;
    name: string;
    address: string;
    host: string;
    /** `managed` goes through Composio. */
    sign_in: ServerSignIn | 'managed';
    header_name: string | null;
    needs_sign_in: boolean;
    /** Whether its key failed a few times in a row. */
    failing: boolean;
    problem: string | null;
    end: End | null;
    all_nanos: boolean;
    nano_ids: number[];
    /** Whether its token also signs in git and gh on their computers. Null where it can't. */
    on_computers: boolean | null;
    /** How many tools nanos may use. */
    tools: number;
    to_review: number;
    /** What Composio calls the app, if it goes through there. */
    managed_app: string | null;
}

export type ToolRule = 'default' | 'allow' | 'ask' | 'block';

type Review = 'seen' | 'new' | 'changed';

/** A tool of a connected server. */
export interface ServerTool {
    id: number;
    name: string;
    description: string;
    inputs: { name: string; description: string; required: boolean }[];
    /** What the server says. Nobody checked it. */
    read_only: boolean;
    rule: ToolRule;
    review: Review;
    /** Why it can't be used. */
    problem: string | null;
    /** Whether some nano has too many tools to get this one too. */
    left_out: boolean;
    /** Whether nanos get text about it that isn't here. */
    says_more: boolean;
    /** Everything nanos are told about its inputs, if that's more, until someone looked at it. */
    unread_inputs: unknown;
    /** Sent back with a choice, so it only counts for what was on screen. */
    fingerprint: string;
}

/** Everything a nano is told about a tool. */
export interface ToolText {
    id: number;
    name: string;
    description: string;
    inputs: unknown;
}

/** What a chat needs to describe calls to connected servers. */
export interface Service {
    id: number;
    slug: string;
    name: string;
    /** The app from our list that it is, if it is one. */
    app: string | null;
    needs_sign_in: boolean;
    /** The tools nobody looked at since they appeared or changed, by the name in the call. */
    to_review: Record<string, Review>;
}

type FileKind = 'folder' | 'file' | 'other';

export interface FileEntry {
    name: string;
    kind: FileKind;
    size: number;
}

/** A nano's computer, as its panel shows it. */
export interface Computer {
    /** Downloading is a part of starting. */
    state: 'on' | 'starting' | 'downloading' | 'off' | 'unavailable';
    browser: 'ready' | 'offline' | 'missing';
    /** Small means that computers get too little memory for one. */
    desktop: 'ready' | 'small' | 'missing';
    /** The name of someone else who has control of its browser or desktop. There’s no picture until they’re done. */
    used_by: string | null;
    /** The screen the nano used last. */
    last_used: ScreenKind;
    /** It lost its sign-ins, not long ago. */
    browser_moved: boolean;
    /** Nothing if computers have no internet access. */
    tailnet: Tailnet | null;
    screenshot: { id: number; address: string; created_at: string } | null;
    folder: string;
    files: { entries: FileEntry[]; truncated: boolean } | null;
    preview: { path: string; text: string | null } | null;
    /** Files it had somewhere else, before computers moved. */
    before: FilesBefore | null;
    error: string | null;
}

/** How a computer does in someone’s Tailscale network. */
export type Tailnet =
    { state: 'off' | 'asleep' | 'connecting' | 'lost' } | { state: 'on'; name: string };

/** A computer a nano had before computers moved. */
export interface OldComputer {
    place: Place;
    name: string;
    brought: 'files' | 'nothing' | 'gone' | null;
    /** The folder its files are in now, unless they're where they were. */
    folder: string | null;
}

export interface FilesBefore {
    state: 'waiting' | 'in_line' | 'moving' | 'done';
    computers: OldComputer[];
    problem: string | null;
}

export type WhenKind =
    | 'manual'
    | 'hourly'
    | 'daily'
    | 'weekdays'
    | 'weekly'
    | 'monthly'
    | 'interval'
    | 'cron'
    | 'once';

/** When a routine runs. Only what its kind needs is filled in. */
export type When = {
    kind: WhenKind;
    minute: number | null;
    time: string | null;
    /** From 1 for Monday. */
    weekday: number | null;
    day: number | null;
    minutes: number | null;
    cron: string | null;
    at: string | null;
};

export interface RoutineRun {
    id: number;
    status: 'queued' | 'running' | 'waiting' | 'completed' | 'failed' | 'stopped';
    result: string;
    /** It asked for something, and nobody answered in time. */
    expired: boolean;
    /** It used all its steps, so there may be work left. */
    reached_limit: boolean;
    /** It had nothing to report. */
    quiet: boolean;
    /** Its check found nothing, so no model was asked. */
    skipped: boolean;
    /** What its check said, if that didn't work. */
    check_said: string | null;
    started_at: string;
    webhook: boolean;
    /** What happened on GitHub, if that started it. */
    github_event: string | null;
}

/** What can happen on GitHub to start a routine. */
export type GithubEvent =
    | 'push'
    | 'issues'
    | 'pull_request'
    | 'pull_request_review'
    | 'pull_request_review_comment'
    | 'issue_comment'
    | 'workflow_run';

/** An event that came in and didn't start a routine. */
export interface SkippedEvent {
    id: number;
    reason: 'words' | 'event' | 'full' | 'often';
    /** What happened on GitHub, if it came from there. */
    github_event: string | null;
    created_at: string;
}

export interface OnBehalf {
    nano_id: number | null;
    name: string;
    mode: ApprovalMode;
    /** Whether a mail led to it. */
    by_mail?: boolean;
}

export interface Routine {
    id: number;
    /** Who it's for, if that's someone else. */
    owner: string | null;
    name: string;
    instruction: string;
    /** Nobody checked it since its nano wrote it, after reading something from outside, or since it was
     * someone else's. */
    unchecked: boolean;
    by_nano: boolean;
    /** The nano that asked for it, or a mail that led to it. Its runs ask at least as often as that one's do. */
    on_behalf: OnBehalf | null;
    /** Its schedules. Without any, only its owner or an event starts it. */
    when: When[];
    /** What an event has to hold one of to start it. */
    only_when: string[];
    /** A command that looks first whether there's anything to do. */
    check: string | null;
    /** Until when it waits for something that happens once, in the time of whoever it's for. */
    wait_until: string | null;
    active: boolean;
    /** Whether what it comes to also goes to Telegram. */
    to_telegram: boolean;
    next_run_at: string | null;
    /** It was paused because it kept failing. One that waits only stopped looking. */
    gave_up: boolean;
    /** Its only time has passed, or it has nothing to wait for any more. */
    over: boolean;
    has_webhook: boolean;
    has_github: boolean;
    /** This and what else its addresses need is only for whoever the routine is for. */
    webhook_id: string | null;
    /** How many keys its webhook has had. */
    webhook_version: number;
    webhook_has_key: boolean;
    github_id: string | null;
    github_version: number;
    github_has_key: boolean;
    github_events: GithubEvent[];
    /** How many events from GitHub wait until it's done. */
    waiting: number;
    runs: RoutineRun[];
    /** The latest events that didn't start it, only for whoever it's for. */
    skipped: SkippedEvent[];
}

/** A skill to pick in a chat. */
export interface SkillChoice {
    name: string;
    /** When to use it. */
    description: string;
}

/** Where on GitHub a skill comes from, down to the commit. */
export interface SkillSource {
    /** As `owner/name`. */
    repository: string;
    branch: string | null;
    folder: string;
    revision: string;
}

/** Steps for one kind of task, which nanos load when they need them. */
export interface Skill extends SkillChoice {
    id: number;
    active: boolean;
    /** Whether a nano wrote it after reading something from outside, and nobody checked it. */
    unchecked: boolean;
    all_nanos: boolean;
    nano_ids: number[];
    /** The nano that last wrote it. */
    author_id: number | null;
    source: SkillSource | null;
}

export interface SkillFile {
    path: string;
    content: string;
}

/** Everything in a skill that a nano can read. */
export interface SkillContents extends SkillChoice {
    steps: string;
    files: SkillFile[];
}

/** A skill on GitHub, as it is at one commit. */
export interface SkillPreview {
    source: SkillSource;
    contents: SkillContents;
    left_out: { path: string; reason: string }[];
    /** Sent back with a yes, so it only counts for this. */
    fingerprint: string;
}

/** What's behind a link to GitHub. */
export type Looked =
    | { kind: 'one'; preview: SkillPreview }
    | { kind: 'several'; folders: string[] }
    | { kind: 'nothing'; problem: string };

/** Something that lets its owner log in without a password. */
export interface SavedPasskey {
    id: number;
    name: string;
    /** The host it was made for, if that's not this one. */
    elsewhere: string | null;
    /** Its device said something only a copy would. */
    copied: boolean;
    last_used_at: string | null;
    created_at: string;
}

/** A browser someone is logged in with. */
export interface LoggedInDevice {
    id: number;
    user_agent: string;
    last_seen_at: string;
    created_at: string;
}

export type FeedEvent =
    | { type: 'connected' }
    | { type: 'changed'; nano_id: number }
    | { type: 'shared_changed' }
    | { type: 'list_changed'; list_id: number }
    | { type: 'page_changed'; page_id: number }
    | { type: 'artifact_data_changed'; page_id: number }
    | { type: 'guests_changed'; page_id: number }
    | { type: 'guest_chat_changed'; page_id: number }
    | { type: 'comments_changed'; page_id: number }
    | { type: 'tasks_changed'; space_id: number }
    | { type: 'moved' }
    | { type: 'logged_out' }
    | {
          type: 'draft';
          nano_id: number;
          group_id: number | null;
          side_chat_id: number | null;
          subagent_id: number | null;
          draft: Draft;
      };

/** What came to a draft since the one before. `lib/feed-line.ts` makes a whole one of it, so pages never see this. */
export interface DraftAdded {
    type: 'draft_added';
    nano_id: number;
    group_id: number | null;
    side_chat_id: number | null;
    subagent_id: number | null;
    after: number;
    version: number;
    text: string;
    /** The calls that are new or changed, by their place. */
    tools: [place: number, tool: ToolUse][];
}

/** What some calls to models took. */
export interface Figures {
    calls: number;
    /** With what came from the provider's cache. */
    input_tokens: number;
    cached_tokens: number;
    output_tokens: number;
    /** An estimate in dollars, without what a plan covers. */
    cost: number;
    /** What the part on a ChatGPT plan would have cost with a key. */
    plan_value: number;
    /** Calls outside a plan whose cost isn't known. */
    unpriced: number;
    /** How long someone spoke. */
    seconds: number;
    /** How much was read aloud. */
    characters: number;
}

type UsageRange = 'week' | 'month' | 'this_month' | 'all';

export interface UsageChoice {
    value: string;
    label: string;
}

export interface UsageReport {
    range: UsageRange;
    nano: number | null;
    model: string | null;
    /** The first day, or null for everything. */
    from: string | null;
    to: string;
    totals: Figures;
    /** Only the days with something on them. */
    days: (Figures & { date: string })[];
    models: (Figures & { key: string; model: string; provider: string; on_plan: boolean })[];
    /** Each with its models, the one it used most first. */
    nanos: (Figures & { id: number | null; name: string; models: string[] })[];
    nano_choices: UsageChoice[];
    model_choices: UsageChoice[];
}

/** The tokens nanos used of one ChatGPT plan. */
export interface PlanUse {
    id: number;
    account: string | null;
    five_hours: number;
    week: number;
    month: number;
}

/** What OpenRouter says is left on a key, in dollars. */
export interface Allowance {
    limit: { total: number; left: number; resets: string | null } | null;
    spent_today: number;
    spent_this_week: number;
    spent_this_month: number;
}
