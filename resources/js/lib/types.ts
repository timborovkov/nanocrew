/** What the server shares with every signed-in page. */
export interface SharedProps {
    [key: string]: unknown;
    appName: string;
    userName: string | null;
    crew: Member[];
    archived: Archived[];
    mainModel: MainModel | null;
}

export type ApprovalMode = 'ask' | 'auto' | 'never';

/** What a rule is about: a tool by its name, or a site. */
export interface RuleTarget {
    kind: 'tool' | 'site';
    value: string;
}

export interface Rule extends RuleTarget {
    id: number;
    effect: 'allow' | 'ask' | 'block';
}

/** One call its owner has to answer. */
export interface Question {
    id: string;
    tool: string;
    arguments: Record<string, unknown>;
    reason: string | null;
    /** The memory entry it changes, as the nano saw it. */
    entry: MemoryEntry | null;
}

export interface MemoryEntry {
    id: number;
    text: string;
    shared: boolean;
}

export type Status = 'ready' | 'working' | 'waiting';

export type Color = 'orange' | 'teal' | 'blue' | 'amber' | 'pink' | 'green';

/** One nano in the sidebar. */
export interface Member {
    id: number;
    name: string;
    role: string;
    color: Color;
    glyph: number;
    status: Status;
    preview: string;
    at: string | null;
}

/** One nano set aside. */
export type Archived = Pick<Member, 'id' | 'name' | 'color' | 'glyph'>;

export interface Nano {
    id: number;
    name: string;
    role: string;
    /** Its instructions. */
    job: string;
    color: Color;
    glyph: number;
    /** When it asks first, or null to follow the account. */
    approval_mode: ApprovalMode | null;
    archived_at: string | null;
    model_connection_id: number | null;
    model_name: string | null;
}

export interface Memory {
    id: number;
    text: string;
    by_owner: boolean;
    /** Whether a nano saved it after reading something from outside, and nobody checked it. */
    unchecked: boolean;
    author_id: number | null;
    updated_at: string;
}

/** The model nanos use when they don't have their own. */
export interface MainModel {
    /** Empty while it's the one from the server's `.env`. */
    connection_id: number | null;
    name: string | null;
    /** The one from the server's `.env`, if it can be used. */
    server: string | null;
}

export type Provider = 'anthropic' | 'open_ai' | 'open_router' | 'gemini' | 'xai' | 'compatible';

/** A provider someone connected. Its key stays on the server. */
export interface Connection {
    id: number;
    provider: Provider;
    label: string;
    address: string | null;
    has_key: boolean;
    /** Whether the key was seen to work. */
    checked: boolean;
    key_hint: string | null;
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
}

/** A message that was answered, as it shows above the answer. */
export interface Quote {
    key: string;
    /** Null once it's gone. */
    original: { by: Said['by']; text: string } | null;
}

export interface Said {
    kind: 'said';
    key: string;
    by: 'user' | 'assistant';
    text: string;
    trigger: 'message' | 'recovery';
    files: SentFile[];
    /** The message this one answers. */
    reply_to: Quote | null;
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
}

export interface ToolOutput {
    kind: string;
    value: unknown;
}

export type Entry = Said | ({ kind: 'used' } & ToolUse);

/** What a nano has done in its current step, before it's saved. */
export interface Draft {
    version: number;
    run_id: number | null;
    text: string;
    tools: ToolUse[];
}

/** The calls of one step that wait for one answer. */
export interface Card {
    /** The message they're in. */
    message_id: number;
    questions: Question[];
    /** What “Always allow” would save. Null when these can only be allowed once. */
    offer: RuleTarget | null;
}

/** How one piece of work went. */
export interface Work {
    status: 'queued' | 'running' | 'waiting' | 'steered' | 'completed' | 'failed' | 'stopped';
    /** Without the time it waited for an answer. */
    worked_ms: number;
}

/** Part of a chat from before what `Chat` has, around one message. */
export interface Earlier {
    entries: Entry[];
    runs: Record<string, Work>;
    /** Whether messages between this part and the rest are missing. */
    gap: boolean;
}

export interface Chat {
    entries: Entry[];
    /** How the runs behind the entries went, by their ID. */
    runs: Record<string, Work>;
    /** What waits for an answer, oldest first. The nano may have moved on to something else. */
    cards: Card[];
    queued: {
        id: number;
        key: string;
        text: string;
        files: SentFile[];
        reply_to: Quote | null;
    }[];
    draft: Draft;
    working: boolean;
    error: string | null;
}

export type FileKind = 'folder' | 'file' | 'other';

export interface FileEntry {
    name: string;
    kind: FileKind;
    size: number;
    modified_at: string | null;
}

/** A nano's computer, as its panel shows it. */
export interface Computer {
    state: 'on' | 'off' | 'unavailable';
    browser: 'ready' | 'offline' | 'missing';
    screenshot: { id: number; address: string; created_at: string } | null;
    folder: string;
    files: { entries: FileEntry[]; truncated: boolean } | null;
    preview: { path: string; text: string | null } | null;
    error: string | null;
}

export type FeedEvent =
    | { type: 'connected' }
    | { type: 'changed'; nano_id: number }
    | { type: 'shared_changed' }
    | { type: 'draft'; nano_id: number; draft: Draft };
