/** What the server shares with every signed-in page. */
export interface SharedProps {
    [key: string]: unknown;
    appName: string;
    userName: string | null;
    crew: Member[];
    archived: Archived[];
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
    auto_approve: boolean;
    archived_at: string | null;
}

export interface Memory {
    id: number;
    text: string;
    by_owner: boolean;
    author_id: number | null;
    updated_at: string;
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

export type FeedEvent =
    | { type: 'connected' }
    | { type: 'changed'; nano_id: number }
    | { type: 'shared_changed' }
    | { type: 'draft'; nano_id: number; draft: Draft };
