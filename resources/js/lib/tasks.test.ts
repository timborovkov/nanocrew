import { describe, expect, test } from 'bun:test';

import {
    addressOf,
    clashes,
    doersOf,
    dueOf,
    isChanged,
    landingPlace,
    moveTask,
    problemOf,
    readLook,
    sayChange,
    sinceSaved,
    statusIn,
    statusOf,
    taskAt,
    typed,
    withMoves,
    writerOf,
} from './tasks';
import type { TaskBoard, TaskCard, TaskChange, TaskStatus } from './tasks';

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

    test('names the year only when it is far away', () => {
        expect(due('2026-08-20')?.label).not.toContain('2026');
        expect(due('2027-08-20')?.label).toContain('2027');
        expect(
            dueOf({ due_on: '2027-01-07', status: 'todo' }, new Date(2026, 11, 24))?.label,
        ).not.toContain('2027');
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
    const nanos = [{ id: 2, name: 'Scout', glyph: 4, color: '#0d7a64', picture: 'fox' }];
    const archived = { key: 'nano-9', name: 'Old one', face: null };

    expect(doersOf(people, nanos, 1)).toEqual([
        { value: 'person-1', label: 'Ann (you)', name: 'Ann', face: null },
        { value: 'person-2', label: 'Ben', name: 'Ben', face: null },
        {
            value: 'nano-2',
            label: 'Scout',
            name: 'Scout',
            face: { id: 2, glyph: 4, color: '#0d7a64', picture: 'fox' },
        },
    ]);
    expect(doersOf(people, nanos, 1, archived).at(-1)).toEqual({
        value: 'nano-9',
        label: 'Old one',
        name: 'Old one',
        face: null,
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

    test('goes on from what was saved meanwhile', () => {
        const sent = typed(undefined, 'Pay', ' Pay  rent ');
        const next = sinceSaved('title', typed(sent, 'Pay', 'Pay rent today'), sent);

        expect(sinceSaved('title', sent, sent)).toBeUndefined();
        expect(sinceSaved('title', sent, undefined)).toBe(sent);
        expect(next).toEqual({ base: 'Pay rent', value: 'Pay rent today' });
        expect(clashes(next, 'Pay rent')).toBe(false);
        expect(clashes(next, 'Pay the bill')).toBe(true);
    });
});

describe('a card that is moved', () => {
    const card = (id: number, more: Partial<TaskCard> = {}): TaskCard => ({
        id,
        number: id,
        version: 1,
        title: `Task ${id}`,
        status: 'todo',
        priority: 'normal',
        due_on: null,
        doer: null,
        comments: 0,
        may_delete: true,
        ...more,
    });
    const doing = [
        card(1, { priority: 'urgent' }),
        card(2, { due_on: '2026-05-04' }),
        card(5),
        card(9),
        card(3, { priority: 'low' }),
    ];
    const place = (more: Partial<TaskCard>, id = 7) => landingPlace(card(id, more), 'doing', doing);

    test('lands where the server puts it', () => {
        expect(place({ priority: 'urgent' })).toBe(1);
        expect(place({ priority: 'urgent' }, 0)).toBe(0);
        expect(place({ priority: 'high' })).toBe(1);
        expect(place({ due_on: '2026-05-03' })).toBe(1);
        expect(place({ due_on: '2026-05-05' })).toBe(2);
        expect(place({})).toBe(3);
        expect(place({ priority: 'low' })).toBe(5);
        expect(landingPlace(card(7), 'done', doing)).toBe(0);
    });

    test('is in the other column at once, and counts there', () => {
        const column = (status: TaskStatus, count: number, tasks: TaskCard[]) => ({
            status,
            count,
            tasks,
        });
        const board: TaskBoard = {
            columns: [column('todo', 60, [card(7), card(8)]), column('done', 1, [card(4)])],
            total: 61,
        };
        const moved = moveTask(board, 7, 'done');

        expect(moved.columns.map(({ count }) => count)).toEqual([59, 2]);
        expect(moved.columns[1]?.tasks.map(({ id, status }) => [id, status])).toEqual([
            [7, 'done'],
            [4, 'todo'],
        ]);
        expect(moveTask(board, 7, 'todo')).toBe(board);
        expect(moveTask(board, 99, 'done')).toBe(board);

        // An answer about the task they left opens nothing...
        const sent = { ...card(7), description: '', as_of: '' };

        expect(taskAt(sent, 7)).toBe(sent);
        expect(taskAt(sent, 8)).toBeNull();
        expect(taskAt(sent, undefined)).toBeNull();

        // It goes by where it is now, whatever it was when someone picked it up...
        expect(statusIn(moved.columns, card(7))).toBe('done');
        expect(statusIn(moved.columns, card(99, { status: 'review' }))).toBe('review');

        const waiting = [
            { id: 7, status: 'done' },
            { id: 8, status: 'done' },
            { id: 7, status: 'todo' },
        ] as const;
        const later = withMoves(board, waiting);

        expect(later.columns.map(({ tasks }) => tasks.map(({ id }) => id))).toEqual([[7], [8, 4]]);
        expect(statusOf(card(8), waiting)).toBe('done');

        const gone = withMoves(board, [{ id: 7, status: null }]);

        expect(gone.columns[0]?.count).toBe((board.columns[0]?.count ?? 0) - 1);
        expect(gone.columns.flatMap(({ tasks }) => tasks.map(({ id }) => id))).not.toContain(7);
        expect(gone.total).toBe(board.total - 1);
        // They took it back before it was gone...
        expect(
            withMoves(board, [
                { id: 7, status: null },
                { id: 7, status: 'todo' },
            ]),
        ).toBe(board);
        expect(statusOf(card(7, { status: 'done' }), waiting)).toBe('todo');
        expect(statusOf(card(9), waiting)).toBe('todo');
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
