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

/** Whether it still has something to do, at work or in line, so it can be stopped. */
export function isCodingOrWaits({ state }: Pick<CodingSession, 'state'>): boolean {
    return state === 'working' || state === 'in_line';
}

/** What to say about a chat in which only coding agents are at work. */
export function codingStatus(sessions: CodingSession[]): string | undefined {
    const working = sessions.filter(isCoding).length;
    const waiting = sessions.filter(isCodingOrWaits).length - working;

    if (working === 0) {
        return waiting === 0 ? undefined : `${agents(waiting)} in line`;
    }

    // Both have to fit beside a nano on a phone...
    return waiting === 0 ? `${agents(working)} at work` : `${working} coding, ${waiting} in line`;
}

function agents(count: number): string {
    return count === 1 ? '1 coding agent' : `${count} coding agents`;
}

const STATES: Record<CodingSession['state'], string> = {
    in_line: 'Waiting for its turn',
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

/** How long it worked. Those from before that was measured have no time, and neither has one in line. */
export function codedFor(
    { state }: Pick<CodingSession, 'state'>,
    workedMs: number,
): string | undefined {
    return state === 'in_line' || workedMs <= 0 ? undefined : duration(workedMs);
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

    if (state === 'in_line') {
        return 'Only so many coding agents can work for you at once. This one starts by itself when it’s its turn.';
    }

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
