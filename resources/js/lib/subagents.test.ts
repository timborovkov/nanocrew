import { expect, test } from 'bun:test';

import {
    hasOwnAtWork,
    placesOf,
    stepsOf,
    subagentAddress,
    subagentStatus,
    whyWithoutSteps,
    workedFor,
} from '@/lib/subagents';
import type { Entry, Subagent, ToolUse } from '@/lib/types';

const subagent = (id: number, more: Partial<Subagent> = {}): Subagent => ({
    id,
    nano_id: 1,
    run_id: 1,
    call_id: `call-${id}`,
    name: 'Research',
    task: 'Look',
    state: 'working',
    result: null,
    error: null,
    is_own: true,
    now: null,
    worked_ms: 0,
    ...more,
});

const call = (key: string, tool: string, value?: unknown, more: Partial<ToolUse> = {}): Entry => ({
    kind: 'used',
    key,
    id: 'call-1',
    run_id: 1,
    tool,
    arguments: {},
    output: value === undefined ? null : { kind: 'json', value },
    failed: false,
    denied: false,
    ...more,
});

const shown = (entries: Entry[], subagents: Subagent[]) => {
    const { at, loose } = placesOf(entries, subagents);
    const ids = (some: Subagent[]) => some.map(({ id }) => id);

    return {
        at: Object.fromEntries([...at].map(([key, some]) => [key, ids(some)])),
        loose: ids(loose),
    };
};

test('each shows once, where the nano last gave it something to do', () => {
    const started = call('1-0', 'start_subagent', { id: 1 });
    const other = call('1-1', 'start_subagent', { id: 2 });
    const more = call('5-0', 'message_subagent', { id: 1 });

    expect(shown([started, other], [subagent(1), subagent(2)])).toEqual({
        at: { '1-0': [1], '1-1': [2] },
        loose: [],
    });
    expect(shown([started, other, more], [subagent(1), subagent(2)]).at).toEqual({
        '5-0': [1],
        '1-1': [2],
    });
});

test('one that no call in sight is about comes last', () => {
    expect(shown([], [subagent(3)])).toEqual({ at: {}, loose: [3] });
    // What went wrong isn't about any...
    const refused = call('1-0', 'message_subagent', 'There’s no subagent with that id.');
    expect(shown([refused], [subagent(3)])).toEqual({ at: {}, loose: [3] });
});

test('a call that is not done yet goes by its run, because IDs come back', () => {
    const now = call('draft', 'start_subagent', undefined, { run_id: 2 });

    expect(shown([now], [subagent(1), subagent(2, { run_id: 2, call_id: 'call-1' })])).toEqual({
        at: { draft: [2] },
        loose: [1],
    });
});

test('what older nanos split off still shows', () => {
    const split = call('1-0', 'split_off', { helpers: [{ helper: 1 }, { helper: 2 }, null] });

    expect(shown([split], [subagent(1), subagent(2)]).at).toEqual({ '1-0': [1, 2] });
});

test('a chat says how many are at work, and only yours can be stopped', () => {
    const done = subagent(1, { state: 'done' });
    const inLine = subagent(2, { state: 'in_line' });
    const theirs = subagent(3, { is_own: false });

    expect(subagentStatus([done])).toBeUndefined();
    expect(subagentStatus([done, inLine])).toBe('1 subagent at work');
    expect(subagentStatus([inLine, theirs])).toBe('2 subagents at work');
    expect(hasOwnAtWork([done, theirs])).toBe(false);
    expect(hasOwnAtWork([inLine])).toBe(true);
});

test('time only shows for work that was measured', () => {
    expect(workedFor(subagent(1), 65_000)).toBe('1m 5s');
    expect(workedFor(subagent(1, { state: 'done' }), 0)).toBeUndefined();
    expect(workedFor(subagent(1, { state: 'in_line' }), 5000)).toBeUndefined();
});

test('it says why there are no steps', () => {
    expect(whyWithoutSteps({ gone: null, is_own: true })).toBeUndefined();
    expect(whyWithoutSteps({ gone: 'deleted', is_own: true })).toContain('30 days');
    expect(whyWithoutSteps({ gone: 'deleted', is_own: false })).toContain('Only the person');
    // Nobody ever saw those...
    expect(whyWithoutSteps({ gone: 'never_saved', is_own: true })).not.toContain('deleted');
    expect(whyWithoutSteps({ gone: 'never_saved', is_own: false })).not.toContain('Only');
});

test('its address is the one of the chat it is in', () => {
    expect(subagentAddress('/nanos/1?subagent=2#x', 3)).toBe('/nanos/1?subagent=3');
    expect(subagentAddress('/groups/1?subagent=2')).toBe('/groups/1');
});

test('the task is not repeated among the steps', () => {
    const task: Entry = {
        kind: 'said',
        key: '1',
        by: 'user',
        text: 'Look',
        trigger: 'subagent',
        files: [],
        reply_to: null,
    };
    const step = call('2-0', 'run_command');

    expect(stepsOf([task, step], 'Look')).toEqual([step]);
    expect(stepsOf([{ ...task, text: 'Look again' }], 'Look')).toHaveLength(1);
    expect(stepsOf([], 'Look')).toEqual([]);
});
