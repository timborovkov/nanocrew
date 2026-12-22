/** What the server shares with every signed-in page. */
export interface SharedProps {
    [key: string]: unknown;
    appName: string;
    userName: string | null;
    crew: Member[];
}

export type Status = 'ready' | 'working' | 'waiting';

/** One nano in the sidebar. */
export interface Member {
    id: number;
    name: string;
    status: Status;
    preview: string;
    at: string | null;
}

export interface Nano {
    id: number;
    name: string;
    job: string;
    memory: string;
    auto_approve: boolean;
}

export interface Said {
    kind: 'said';
    key: string;
    by: 'user' | 'assistant';
    text: string;
    trigger: 'message' | 'recovery';
}

export interface ToolUse {
    key: string;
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
    text: string;
    tools: ToolUse[];
}

export interface Chat {
    entries: Entry[];
    approvals: { id: string }[];
    queued: { id: number; text: string }[];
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
    | { type: 'draft'; nano_id: number; draft: Draft };
