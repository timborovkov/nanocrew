import { expect, test } from 'bun:test';

import {
    byWorkplace,
    codedFor,
    codingPlaces,
    codingStatus,
    describeStep,
    whyWithoutCodingSteps,
} from '@/lib/coding-sessions';
import type { CodingSession, Entry, OpenedCoding } from '@/lib/types';

const session = (id: number, more: Partial<CodingSession> = {}): CodingSession => ({
    id,
    run_id: 1,
    call_id: `call-${id}`,
    name: 'the cart',
    agent: 'claude',
    workplace: 'Shop',
    repository: 'mara/shop',
    state: 'working',
    can: { steps: true, follow_up: true, stop: true },
    now: null,
    worked_ms: 0,
    pull: null,
    ...more,
});

const opened = (more: Partial<OpenedCoding>): OpenedCoding => ({
    ...session(1),
    task: 'Fix it',
    steps: [],
    is_forgotten: false,
    error: null,
    pull_request: null,
    ...more,
});

const call = (key: string, tool: string, value?: unknown): Entry => ({
    kind: 'used',
    key,
    id: 'call-1',
    run_id: 1,
    tool,
    arguments: {},
    output: value === undefined ? null : { kind: 'json', value },
    failed: false,
    denied: false,
});

const shown = (entries: Entry[], sessions: CodingSession[]) => {
    const { at, loose } = codingPlaces(entries, sessions);
    const ids = (some: CodingSession[]) => some.map(({ id }) => id);

    return {
        at: Object.fromEntries([...at].map(([key, some]) => [key, ids(some)])),
        loose: ids(loose),
    };
};

test('each shows once, where the nano last sent the agent off', () => {
    const started = call('1-0', 'start_coding', { session: 1 });
    const other = call('1-1', 'start_coding', { session: 2 });
    const between = call('3-0', 'run_command');
    const more = call('5-0', 'continue_coding', { session: 1 });

    expect(shown([started, other], [session(1), session(2)])).toEqual({
        at: { '1-0': [1, 2], '1-1': [] },
        loose: [],
    });
    expect(shown([started, other, between, more], [session(1), session(2)]).at).toEqual({
        '5-0': [1],
        '1-1': [2],
    });
});

test('only those it sent off right after each other are together', () => {
    const entries = [
        call('1-0', 'start_coding', { session: 1 }),
        call('1-1', 'run_command'),
        call('1-2', 'start_coding', { session: 2 }),
        call('1-3', 'start_coding', { session: 3 }),
    ];

    expect(shown(entries, [session(1), session(2), session(3)]).at).toEqual({
        '1-0': [1],
        '1-2': [2, 3],
        '1-3': [],
    });
});

test('each code workplace has its own agents', () => {
    const blog = session(2, { workplace: 'Blog', repository: 'mara/blog' });
    const places = byWorkplace([session(1), blog, session(3)]);

    expect(places.map(({ workplace, sessions }) => [workplace, sessions.length])).toEqual([
        ['Shop', 2],
        ['Blog', 1],
    ]);
});

test('a call that is not done yet goes by its run, and the rest comes last', () => {
    const now = call('draft', 'start_coding');

    expect(shown([now], [session(1), session(2, { run_id: 2, call_id: 'call-1' })])).toEqual({
        at: { draft: [1] },
        loose: [2],
    });
});

test('a chat says how many are at work', () => {
    expect(codingStatus([session(1, { state: 'done' })])).toBeUndefined();
    expect(codingStatus([session(1)])).toBe('1 coding agent at work');
    expect(codingStatus([session(1), session(2)])).toBe('2 coding agents at work');

    const waits = session(3, { state: 'in_line' });
    expect(codingStatus([waits])).toBe('1 coding agent in line');
    expect(codingStatus([session(1), waits, waits])).toBe('1 coding, 2 in line');
});

test('one in line has no time, also if it worked before', () => {
    expect(codedFor({ state: 'in_line' }, 60_000)).toBeUndefined();
    expect(codedFor({ state: 'done' }, 60_000)).toBeDefined();
});

test('what an agent did shows its hidden characters', () => {
    expect(describeStep({ kind: 'ran', text: 'ls \u202E-l' })).toBe('ls ⟨U+202E⟩-l');
    expect(describeStep({ kind: 'changed', text: 'cart.rs' })).toBe('Edit cart.rs');
});

test('a panel without steps says why', () => {
    const can = { steps: false, follow_up: true, stop: true };

    expect(whyWithoutCodingSteps(opened({ agent: 'vibe', can }))).toContain(
        'doesn’t show its steps',
    );
    expect(whyWithoutCodingSteps(opened({}))).toBeUndefined();
    expect(whyWithoutCodingSteps(opened({ state: 'in_line', can }))).toContain('starts by itself');
    expect(whyWithoutCodingSteps(opened({ state: 'done', is_forgotten: true }))).toContain(
        '30 days',
    );
    expect(whyWithoutCodingSteps(opened({ state: 'over' }))).toContain('before Nanocrew kept');
});
