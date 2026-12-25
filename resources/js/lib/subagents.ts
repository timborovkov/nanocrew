import { duration } from '@/lib/activity';
import { outputOf } from '@/lib/teamwork';
import type { Entry, OpenedSubagent, Subagent, ToolUse } from '@/lib/types';

/** Where the lines of a chat's subagents go. */
export interface Places {
    /** By the key of the call that they show up in place of. */
    at: Map<string, Subagent[]>;
    /** Those that no call in sight is about. They come last. */
    loose: Subagent[];
}

/**
 * Each has one line, where the nano last gave it something to do. Every other call about it stays as it
 * was, so nothing in a chat says twice how it's doing.
 */
export function placesOf(entries: Entry[], subagents: Subagent[]): Places {
    const latest = new Map<Subagent, string>();

    for (const entry of entries) {
        if (entry.kind === 'used') {
            for (const subagent of aboutThem(entry, subagents)) {
                latest.set(subagent, entry.key);
            }
        }
    }

    const at = new Map<string, Subagent[]>();

    for (const [subagent, key] of latest) {
        at.set(key, [...(at.get(key) ?? []), subagent]);
    }

    return { at, loose: subagents.filter((subagent) => !latest.has(subagent)) };
}

function aboutThem(use: ToolUse, subagents: Subagent[]): Subagent[] {
    const output = outputOf(use);

    switch (use.tool) {
        case 'start_subagent':
            // Until it's done only the call links them, and some providers use an ID again later...
            return subagents.filter(({ id, call_id: call, run_id: run }) =>
                use.output ? id === output.id : call === use.id && run === use.run_id,
            );
        case 'message_subagent':
            return subagents.filter(({ id }) => id === output.id);
        // What nanos did before there were subagents...
        case 'split_off': {
            const parts = Array.isArray(output.helpers) ? output.helpers : [];
            const ids = new Set(parts.map((part: { helper?: unknown } | null) => part?.helper));

            return subagents.filter(({ id }) => ids.has(id));
        }
        default:
            return [];
    }
}

/** The address of the chat that's open, with this one beside it. Without one, only the chat. */
export function subagentAddress(url: string, id?: number): string {
    const chat = url.split(/[?#]/)[0] ?? '';

    return id === undefined ? chat : `${chat}?subagent=${id}`;
}

/** Only the panel's part of the page loads, and the chat stays where it is. It takes the place of an artifact. */
export const BESIDE = {
    only: ['subagent', 'artifact', 'views'],
    async: true,
    preserveScroll: true,
    preserveState: true,
};

/** What it was told and did, without the task it began with, which the panel shows by itself. */
export function stepsOf(entries: Entry[], task: string): Entry[] {
    const [first, ...others] = entries;

    return first?.kind === 'said' && first.by === 'user' && first.text === task ? others : entries;
}

/** Why its steps don't show, if they don't. */
export function whyWithoutSteps({
    gone,
    is_own: isOwn,
}: Pick<OpenedSubagent, 'gone' | 'is_own'>): string | undefined {
    if (gone === 'never_saved') {
        return 'It’s from before Nanocrew kept the steps of a subagent.';
    }

    if (!isOwn) {
        return 'Only the person it works for sees its steps.';
    }

    return gone === 'deleted' ? 'Its steps were deleted after 30 days.' : undefined;
}

/** Whether there's more to come from it. */
export function isAtWork({ state }: Subagent): boolean {
    return state === 'working' || state === 'in_line';
}

/** Whether one of them works for whoever is looking, so they can stop it. */
export function hasOwnAtWork(subagents: Subagent[]): boolean {
    return subagents.some((subagent) => subagent.is_own && isAtWork(subagent));
}

/** What to say about a chat in which only subagents are at work. */
export function subagentStatus(subagents: Subagent[]): string | undefined {
    const count = subagents.filter(isAtWork).length;

    if (count === 0) {
        return undefined;
    }

    return count === 1 ? '1 subagent at work' : `${count} subagents at work`;
}

const STATES: Record<Subagent['state'], string> = {
    in_line: 'Waiting for its turn',
    working: 'Working',
    done: 'Done',
    unfinished: 'Reached its limit',
    failed: 'Failed',
    stopped: 'Stopped',
};

export function stateOf({ state }: Subagent): string {
    return STATES[state];
}

/** How long it worked. Ones from before that was measured have no time, and neither has one in line. */
export function workedFor({ state }: Subagent, workedMs: number): string | undefined {
    return state === 'in_line' || workedMs <= 0 ? undefined : duration(workedMs);
}
