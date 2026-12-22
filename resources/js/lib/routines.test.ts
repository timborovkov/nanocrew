import { expect, test } from 'bun:test';

import { changes, currentRun, summarise } from '@/lib/routines';
import { NEW_WHEN, switchTo } from '@/lib/schedules';
import type { Routine, RoutineRun } from '@/lib/types';

const run = (status: RoutineRun['status']): RoutineRun => ({
    id: 1,
    status,
    result: '',
    expired: false,
    started_at: '2027-01-08T08:00:00Z',
    webhook: false,
});

const routine: Routine = {
    id: 1,
    name: 'News',
    instruction: 'Go.',
    when: switchTo('manual', NEW_WHEN),
    active: true,
    next_run_at: null,
    gave_up: false,
    over: false,
    webhook_id: null,
    runs: [],
};

test('a routine is on the run that has not ended', () => {
    expect(currentRun({ ...routine, runs: [run('completed'), run('failed')] })).toBeUndefined();
    expect(currentRun({ ...routine, runs: [run('waiting'), run('failed')] })?.status).toBe(
        'waiting',
    );
});

test('the summary says what starts it', () => {
    expect(summarise(routine)).toBe('Only when you start it');
    expect(summarise({ ...routine, webhook_id: 'a' })).toBe('When its webhook is called');
    expect(
        summarise({
            ...routine,
            webhook_id: 'a',
            when: { ...routine.when, kind: 'hourly', minute: 0 },
        }),
    ).toBe('Every hour, or by webhook');
    expect(summarise({ ...routine, gave_up: true })).toStartWith('Paused');
});

test('only what changed is saved', () => {
    const before = { name: 'News', instruction: 'Go.', when: NEW_WHEN };

    expect(changes(before, { ...before, when: { ...NEW_WHEN } })).toEqual({});
    expect(changes(before, { ...before, name: 'Weather' })).toEqual({ name: 'Weather' });
    expect(changes(before, { ...before, when: { ...NEW_WHEN, time: '10:00' } })).toEqual({
        when: { ...NEW_WHEN, time: '10:00' },
    });
});
