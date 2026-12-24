import { describe, expect, test } from 'bun:test';

import {
    addressOf,
    clashes,
    doersOf,
    dueOf,
    isChanged,
    problemOf,
    readLook,
    sayChange,
    typed,
    writerOf,
} from './tasks';
import type { TaskChange } from './tasks';

function change(more: Partial<TaskChange>): TaskChange {
    return {
        kind: 'change',
        id: 1,
        at: '2026-05-04T12:00:00Z',
        person: 'Ann',
        nano: null,
        part: 'made',
        before: null,
        after: null,
        note: null,
        ...more,
    };
}

describe('dueOf', () => {
    const now = new Date(2026, 4, 4, 23, 30);
    const due = (due_on: string | null, status: 'todo' | 'done' = 'todo') =>
        dueOf({ due_on, status }, now);

    test('goes by the calendar of whoever looks', () => {
        expect(due(null)).toBeUndefined();
        expect(due('2026-05-03')).toEqual({ label: 'Yesterday', late: true });
        expect(due('2026-05-04')).toEqual({ label: 'Today', late: false });
        expect(due('2026-05-05')).toEqual({ label: 'Tomorrow', late: false });
    });

    test('names the year only when it is another one', () => {
        expect(due('2026-08-20')?.label).not.toContain('2026');
        expect(due('2027-08-20')?.label).toContain('2027');
    });

    test('is never late once the task is finished', () => {
        expect(due('2026-01-01')?.late).toBe(true);
        expect(due('2026-01-01', 'done')?.late).toBe(false);
    });
});

describe('sayChange', () => {
    test('says what happened in words', () => {
        expect(sayChange(change({}))).toBe('added this task');
        expect(sayChange(change({ part: 'status', before: 'todo', after: 'wont_do' }))).toBe(
            'moved this from To do to Won’t do',
        );
        expect(sayChange(change({ part: 'priority', before: 'normal', after: 'urgent' }))).toBe(
            'changed the priority from Normal to Urgent',
        );
        expect(sayChange(change({ part: 'due', before: '2026-05-04' }))).toBe(
            'took away the due date',
        );
        expect(sayChange(change({ part: 'doer', after: 'Ben' }))).toBe('chose Ben to do this');
        expect(sayChange(change({ part: 'doer', before: 'Ben' }))).toBe('took Ben off this');
    });

    test('names nobody when someone left', () => {
        const left = change({ part: 'doer', before: 'Ben', person: null });

        expect(`${writerOf(left)} ${sayChange(left)}`.trim()).toBe(
            'Ben isn’t here any more, so nobody does this now',
        );
    });

    test('spells out characters nobody can see', () => {
        const renamed = change({ part: 'title', before: 'Pay', after: 'Pay\u202Eyap' });

        expect(sayChange(renamed)).not.toContain('\u202E');
    });
});

test('a nano is named with whoever it did it for', () => {
    expect(writerOf(change({}))).toBe('Ann');
    expect(writerOf(change({ nano: 'Scout' }))).toBe('Scout, for Ann');
});

test('whoever does it now stays in the list, even if they could not be picked', () => {
    const people = [
        { id: 1, name: 'Ann' },
        { id: 2, name: 'Ben' },
    ];
    const nanos = [{ id: 2, name: 'Scout' }];
    const archived = { key: 'nano-9', name: 'Old one', face: null };

    expect(doersOf(people, nanos, 1)).toEqual([
        { value: 'person-1', label: 'Ann (you)' },
        { value: 'person-2', label: 'Ben' },
        { value: 'nano-2', label: 'Scout' },
    ]);
    expect(doersOf(people, nanos, 1, archived).at(-1)).toEqual({
        value: 'nano-9',
        label: 'Old one',
    });
    expect(doersOf(people, nanos, 1, { key: 'nano-2', name: 'Scout', face: null })).toHaveLength(3);
});

describe('what someone types', () => {
    test('counts as changed only when it says something else', () => {
        expect(isChanged(undefined, 'Pay')).toBe(false);
        expect(isChanged(typed(undefined, 'Pay', 'Pay '), 'Pay')).toBe(false);
        expect(isChanged(typed(undefined, 'Pay', 'Pay rent'), 'Pay')).toBe(true);
    });

    test('clashes once someone else changed the same text', () => {
        const mine = typed(typed(undefined, 'Pay', 'Pay r'), 'Pay the bill', 'Pay rent');

        expect(clashes(mine, 'Pay')).toBe(false);
        expect(clashes(mine, 'Pay the bill')).toBe(true);
        expect(clashes(mine, 'Pay rent')).toBe(false);
    });
});

describe('the address', () => {
    test('says only what is not usual', () => {
        expect(addressOf(3, readLook('/spaces/3/tasks'))).toBe('/spaces/3/tasks');
        expect(
            addressOf(3, { view: 'table', find: 'a & b', who: 'nano-2', most: 150, task: 12 }),
        ).toBe('/spaces/3/tasks?view=table&find=a+%26+b&who=nano-2&most=150&task=12');
    });

    test('comes back as it was, and nonsense counts as nothing', () => {
        const look = { view: 'deleted', find: 'é', who: 'nobody', most: 150, task: 7 } as const;

        expect(readLook(addressOf(1, look))).toEqual(look);
        expect(readLook('/spaces/1/tasks?view=x&most=-3&task=1.5')).toEqual({
            view: 'board',
            find: '',
            who: '',
            most: 50,
            task: undefined,
        });
    });
});

test('the most useful problem comes first', () => {
    expect(problemOf({ title: 'Too long.', version: 'Someone was first.' })).toBe(
        'Someone was first.',
    );
    expect(problemOf({ title: 'Too long.' })).toBe('Too long.');
    expect(problemOf({})).toBeUndefined();
});
