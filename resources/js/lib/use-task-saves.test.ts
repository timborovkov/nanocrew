import { beforeEach, expect, spyOn, test } from 'bun:test';

import { router } from '@inertiajs/react';

import { TASK_PROPS } from '@/lib/tasks';
import type { TaskBoard, TaskCard } from '@/lib/tasks';
import { createTaskSaves } from '@/lib/use-task-saves';

type Visit = NonNullable<Parameters<typeof router.patch>[2]>;

const card: TaskCard = {
    id: 7,
    number: 7,
    version: 1,
    title: 'Order flour',
    status: 'todo',
    priority: 'normal',
    due_on: null,
    doer: null,
    comments: 0,
    may_delete: true,
};
const sent: { body: unknown; visit: Visit }[] = [];
const reload = spyOn(router, 'reload');
const patch = spyOn(router, 'patch');

beforeEach(() => {
    sent.length = 0;
    reload.mockReset();
    patch.mockReset().mockImplementation((_url, body, visit = {}) => {
        sent.push({ body, visit: visit as Visit });
    });
});

/** Whatever the callbacks of a visit are called with here is what `useTaskSaves` reads of it. */
function finish(at: number): void {
    sent[at]?.visit.onFinish?.({} as Parameters<NonNullable<Visit['onFinish']>>[0]);
}

test('each save waits for the one before it, and sends the version on screen by then', async () => {
    const versions = new Map([[7, 4]]);
    const problems: (string | undefined)[] = [];
    const saves = createTaskSaves(
        (id) => versions.get(id),
        (problem) => problems.push(problem),
    );

    saves.change(card, { priority: 'high' });
    saves.change(card, { status: 'done' });
    saves.change({ ...card, id: 8 }, { title: 'Not on screen' });
    await Bun.sleep(1);
    expect(sent.map(({ body }) => body)).toEqual([{ priority: 'high', version: 4 }]);

    versions.set(7, 5);
    finish(0);
    await Bun.sleep(1);
    expect(sent[1]?.body).toEqual({ status: 'done', version: 5 });

    // One that was refused doesn't hold up the next, and shows what's there now...
    sent[1]?.visit.onError?.({ version: 'Someone was first.' });
    expect(problems).toEqual(['Someone was first.']);
    expect(reload).toHaveBeenCalledWith({ only: TASK_PROPS });
    finish(1);
    await Bun.sleep(1);
    expect(sent[2]?.body).toEqual({ title: 'Not on screen', version: 1 });
    finish(2);
});

test('only moving a card shows before the server answers', async () => {
    const saves = createTaskSaves(
        () => 1,
        () => {},
    );
    const board: TaskBoard = {
        columns: [
            { status: 'todo', count: 1, tasks: [card] },
            { status: 'done', count: 0, tasks: [] },
        ],
        total: 1,
    };
    const early = (at: number) =>
        sent[at]?.visit.optimistic?.({ board } as never) as { board: TaskBoard } | undefined;

    saves.change(card, { status: 'done' });
    await Bun.sleep(1);
    expect(early(0)?.board.columns.map(({ count }) => count)).toEqual([0, 1]);
    finish(0);

    saves.change(card, { title: 'Order rye' });
    await Bun.sleep(1);
    expect(early(1)).toBeUndefined();
    finish(1);
});
