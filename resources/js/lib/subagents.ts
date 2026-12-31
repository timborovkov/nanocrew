import { duration } from '@/lib/activity';
import { outputOf } from '@/lib/teamwork';
import type { Entry, OpenedSubagent, Subagent, ToolUse } from '@/lib/types';

/** Where the lines go for work beside a chat, such as that of its subagents. */
export interface Places<Work> {
    /** By the key of the call that they show up in place of. */
    at: Map<string, Work[]>;
    /** Those that no call in sight is about. They come last. */
    loose: Work[];
}

/**
 * Each has one line, where the nano last gave it something to do. Every other call about it stays as it
 * was, so nothing in a chat says twice how it's doing.
 */
export function placesOf(entries: Entry[], subagents: Subagent[]): Places<Subagent> {
    return latestPlaces(entries, subagents, aboutThem);
}

/** Puts each piece of work at the last call that's `about` it. */
export function latestPlaces<Work>(
    entries: Entry[],
    all: Work[],
    about: (use: ToolUse, all: Work[]) => Work[],
): Places<Work> {
    const latest = new Map<Work, string>();

    for (const entry of entries) {
        if (entry.kind === 'used') {
            for (const work of about(entry, all)) {
                latest.set(work, entry.key);
            }
        }
    }

    const at = new Map<string, Work[]>();

    for (const [work, key] of latest) {
        at.set(key, [...(at.get(key) ?? []), work]);
    }

    return { at, loose: all.filter((work) => !latest.has(work)) };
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

const KINDS: Record<Subagent['kind'], string | undefined> = {
    general: undefined,
    coding: 'Coding',
    writing: 'Writing',
    review: 'Review',
};

/** What kind of work it's made for, unless it's for any. */
export function madeFor({ kind }: Pick<Subagent, 'kind'>): string | undefined {
    return KINDS[kind];
}

const STATES: Record<Subagent['state'], string> = {
    in_line: 'Waiting for its turn',
    working: 'Working',
    done: 'Done',
    unfinished: 'Got stuck',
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
