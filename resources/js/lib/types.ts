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

/** A file sent with a message. */
export interface SentFile {
    id: number;
    name: string;
    size: number;
    image: boolean;
}

export interface Said {
    kind: 'said';
    key: string;
    by: 'user' | 'assistant';
    text: string;
    trigger: 'message' | 'recovery';
    files: SentFile[];
    /** When it was saved. A reply that's still being written has no time yet. */
    at?: string;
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
    queued: { id: number; text: string; files: SentFile[] }[];
    draft: Draft;
    working: boolean;
    error: string | null;
}

export type FeedEvent =
    | { type: 'connected' }
    | { type: 'changed'; nano_id: number }
    | { type: 'draft'; nano_id: number; draft: Draft };
