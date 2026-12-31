import { duration } from '@/lib/activity';
import { AGENTS } from '@/lib/coding';
import { reveal } from '@/lib/reveal';
import { latestPlaces } from '@/lib/subagents';
import type { Places } from '@/lib/subagents';
import { outputOf } from '@/lib/teamwork';
import type { CodingSession, CodingStep, Entry, OpenedCoding, ToolUse } from '@/lib/types';

/**
 * Each shows once, where the nano last sent the agent off. Those it sent off right after each other are
 * together at the first, and nothing is left at the others.
 */
export function codingPlaces(entries: Entry[], sessions: CodingSession[]): Places<CodingSession> {
    const { at, loose } = latestPlaces(entries, sessions, aboutThem);
    let first: string | undefined;

    for (const { key } of entries) {
        const here = at.get(key);

        if (here && first !== undefined) {
            at.set(first, [...(at.get(first) ?? []), ...here]);
            at.set(key, []);
        } else {
            first = here && key;
        }
    }

    return { at, loose };
}

/** The sessions of one code workplace. */
export interface AtWorkplace {
    workplace: string;
    repository: string;
    sessions: CodingSession[];
}

export function byWorkplace(sessions: CodingSession[]): AtWorkplace[] {
    const places = new Map<string, AtWorkplace>();

    for (const session of sessions) {
        const { workplace, repository } = session;
        const key = `${workplace}\n${repository}`;
        const place = places.get(key) ?? { workplace, repository, sessions: [] };

        place.sessions.push(session);
        places.set(key, place);
    }

    return [...places.values()];
}

function aboutThem(use: ToolUse, sessions: CodingSession[]): CodingSession[] {
    if (use.tool !== 'start_coding' && use.tool !== 'continue_coding') {
        return [];
    }

    // Until it's done only the call links them, and some providers use an ID again later...
    return sessions.filter(({ id, call_id: call, run_id: run }) =>
        use.output ? id === outputOf(use).session : call === use.id && run === use.run_id,
    );
}

export function isCoding({ state }: Pick<CodingSession, 'state'>): boolean {
    return state === 'working';
}

/** What to say about a chat in which only coding agents are at work. */
export function codingStatus(sessions: CodingSession[]): string | undefined {
    const count = sessions.filter(isCoding).length;

    if (count === 0) {
        return undefined;
    }

    return count === 1 ? '1 coding agent at work' : `${count} coding agents at work`;
}

const STATES: Record<CodingSession['state'], string> = {
    working: 'Working',
    done: 'Done',
    unfinished: 'Didn’t finish',
    failed: 'Failed',
    stopped: 'Stopped',
    over: 'Over',
};

export function codingState({ state }: Pick<CodingSession, 'state'>): string {
    return STATES[state];
}

/** How long it worked. Those from before that was measured have no time. */
export function codedFor(workedMs: number): string | undefined {
    return workedMs > 0 ? duration(workedMs) : undefined;
}

/** What it did in a step, in one line. */
export function describeStep({ kind, text: written }: CodingStep): string {
    const text = reveal(written);

    switch (kind) {
        case 'changed':
            return `Edit ${text}`;
        case 'read':
            return `Read ${text}`;
        case 'searched':
            return `Look for “${text}”`;
        case 'looked_up':
            return `Look up “${text}”`;
        case 'used':
            return `Use ${text}`;
        case 'told':
        case 'said':
        case 'ran':
            return text;
    }
}

/** Why there are no steps, or fewer than someone may expect. */
export function whyWithoutCodingSteps(session: OpenedCoding): string | undefined {
    const { state, agent, can, steps, is_forgotten: isForgotten } = session;

    if (isCoding(session) && !can.steps) {
        return `${AGENTS[agent].name} doesn’t show its steps. What it says at the end comes here.`;
    }

    if (steps.length > 0 || isCoding(session)) {
        return undefined;
    }

    if (isForgotten) {
        return 'Its steps were deleted after 30 days.';
    }

    return state === 'over'
        ? 'It’s from before Nanocrew kept the steps of a coding agent.'
        : undefined;
}
