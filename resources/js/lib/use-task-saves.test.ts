import { beforeEach, expect, spyOn, test } from 'bun:test';

import { router } from '@inertiajs/react';

import { TASK_PROPS, typed } from '@/lib/tasks';
import type { TaskCard, TaskDetail, TaskMove, WaitingMove } from '@/lib/tasks';
import { createTaskSaves } from '@/lib/use-task-saves';
import type { Shown } from '@/lib/use-task-saves';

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
const sent: { url: string; body: unknown; visit: Visit }[] = [];
const reload = spyOn(router, 'reload');
const patch = spyOn(router, 'patch');
const remove = spyOn(router, 'delete');

/** What the page shows, the problems it hears of, and the moves that wait. */
let shown: Shown;
let problems: (string | undefined)[] = [];
let waiting: readonly WaitingMove[] = [];

beforeEach(() => {
    sent.length = 0;
    problems = [];
    waiting = [];
    show({ version: 4 });
    reload.mockReset();
    patch.mockReset().mockImplementation((url, body, visit = {}) => {
        sent.push({ url: url as string, body, visit: visit as Visit });
    });
    remove.mockReset().mockImplementation((url, visit = {}) => {
        sent.push({ url: url as string, body: undefined, visit: visit as Visit });
    });
});

function show(more: Partial<TaskDetail>, moved: TaskMove | null = null): TaskDetail {
    const open: TaskDetail = { ...card, description: 'Rye', as_of: '', ...more };

    shown = { tasks: [open], open, moved };

    return open;
}

const saving = () =>
    createTaskSaves(
        () => shown,
        (problem) => problems.push(problem),
        (moves) => {
            waiting = moves;
        },
    );

/** The server took it, and the page has its answer. */
async function answer(at: number, moved?: TaskMove): Promise<void> {
    void sent[at]?.visit.onSuccess?.({ props: { moved } } as never);
    await finish(at);
}

async function finish(at: number): Promise<void> {
    sent[at]?.visit.onFinish?.({} as never);
    await Bun.sleep(1);
}

test('each save waits for the one before it, and a move sends the version on screen by then', async () => {
    const saves = saving();

    saves.change(card, { priority: 'high' });
    saves.change(card, { status: 'done' });
    saves.change({ ...card, id: 8 }, { status: 'doing' });
    await Bun.sleep(1);
    expect(sent.map(({ body }) => body)).toEqual([{ priority: 'high', version: 4 }]);

    show({ version: 5 });
    await finish(0);
    expect(sent[1]?.body).toEqual({ status: 'done', version: 5 });

    // One that was refused doesn't hold up the next, and shows what's there now...
    sent[1]?.visit.onError?.({ version: 'Someone was first.' });
    expect(problems).toEqual(['Someone was first.']);
    expect(reload).toHaveBeenCalledWith({ only: TASK_PROPS });
    await finish(1);
    // One that isn't on screen has the version they saw...
    expect(sent[2]?.body).toEqual({ status: 'doing', version: 1 });
    await finish(2);
});

test('a text never replaces one that nobody showed them before they saved', async () => {
    const saves = saving();
    const task = show({ version: 4 });
    const drafts = { description: typed(undefined, 'Rye', 'Rye and wheat') };
    let saved = 0;

    saves.change(task, { priority: 'high' });
    saves.write(task, drafts, () => (saved += 1));
    await Bun.sleep(1);

    // Someone else was faster...
    const theirs = show({ version: 6, description: 'Spelt' });
    await finish(0);
    expect(sent).toHaveLength(1);
    expect(saved).toBe(0);

    // Now they've seen it, and save again...
    saves.write(theirs, drafts, () => (saved += 1));
    await Bun.sleep(1);
    expect(sent[1]?.body).toEqual({ description: 'Rye and wheat', version: 6 });
    await answer(1);
    expect(saved).toBe(1);
});

test('a text goes on top of what else changed, and of what they saved themselves', async () => {
    const saves = saving();
    const task = show({ version: 4 });

    saves.write(task, { title: typed(undefined, 'Order flour', ' Order  rye ') });
    saves.write(task, { title: typed(undefined, 'Order flour', 'Order rye now') });
    await Bun.sleep(1);
    show({ version: 6, title: 'Order rye', description: 'Changed by someone else' });
    await answer(0);
    expect(sent[1]?.body).toEqual({ title: 'Order rye now', version: 6 });
    await finish(1);
});

test('a text goes to its task when another one is open by then', async () => {
    const saves = saving();
    const task = show({ version: 4 });
    const drafts = { title: typed(undefined, 'Order flour', 'Order rye') };

    saves.change(task, { priority: 'high' });
    saves.write(task, drafts);
    saves.write(task, { description: typed(undefined, 'Rye', 'Oats') });
    await Bun.sleep(1);

    // Someone else changed it meanwhile, and nobody showed them. The server sees that by the version...
    show({ id: 8, number: 8, title: 'Bake', version: 2 });
    shown = { ...shown, tasks: [...shown.tasks, { ...card, version: 9 }] };
    await answer(0);
    expect(sent[1]).toMatchObject({ url: '/tasks/7', body: { title: 'Order rye', version: 5 } });
    await finish(1);
    expect(sent[2]?.body).toEqual({ description: 'Oats', version: 5 });
    await finish(2);

    // And no answer takes them back to the task they left...
    expect(sent.map(({ visit }) => visit.preserveUrl)).toEqual([true, true, true]);
});

test('a move shows while it waits, and until it was answered', async () => {
    const saves = saving();
    const early = { ...card, id: 8 };

    saves.change(card, { status: 'doing' });
    saves.change(early, { status: 'done' });
    saves.change(card, { title: 'Order rye' });
    expect(waiting).toEqual([
        { id: 7, status: 'doing' },
        { id: 8, status: 'done' },
    ]);
    await Bun.sleep(1);
    await finish(0);
    expect(waiting).toEqual([{ id: 8, status: 'done' }]);
    await finish(1);
    expect(waiting).toEqual([]);
    await finish(2);
});

test('only a move of their own can be undone', async () => {
    const saves = saving();
    const moves: (TaskMove | undefined)[] = [];
    const change = () =>
        saves.change(card, { status: 'doing' }, { onSaved: (move) => moves.push(move) });

    show({}, { id: 1, task_id: 7 });
    change();
    await Bun.sleep(1);
    await answer(0, { id: 2, task_id: 7 });
    show({}, { id: 2, task_id: 7 });

    // Someone else had put it there already, so the last one is still the same, or of another task...
    change();
    await Bun.sleep(1);
    await answer(1, { id: 2, task_id: 7 });
    change();
    await Bun.sleep(1);
    await answer(2, { id: 3, task_id: 8 });
    expect(moves).toEqual([{ id: 2, task_id: 7 }, undefined, undefined]);

    // It's back at once, and only the server knows if that was still the last one...
    saves.takeBack(7, () => ({ id: 2, task_id: 7 }), 'todo');
    expect(waiting).toEqual([{ id: 7, status: 'todo' }]);
    await Bun.sleep(1);
    expect(sent[3]?.url).toBe('/moves/2');
    await finish(3);
});

test('a move can be undone before it was saved, unless there was none in the end', async () => {
    const saves = saving();
    let saved: TaskMove | undefined;

    const move = () => {
        saves.change(card, { status: 'doing' }, { onSaved: (moved) => (saved = moved) });
        saves.takeBack(7, () => saved, 'todo');
    };

    move();
    expect(waiting.map(({ status }) => status)).toEqual(['doing', 'todo']);
    await Bun.sleep(1);
    await answer(0, { id: 5, task_id: 7 });
    expect(sent[1]?.url).toBe('/moves/5');
    await finish(1);

    // Someone else had put it there, so it stays...
    show({}, { id: 5, task_id: 7 });
    move();
    await Bun.sleep(1);
    await answer(2, { id: 5, task_id: 7 });
    expect(sent).toHaveLength(3);
    expect(waiting).toEqual([]);
});

test('a task is gone while it is being deleted, and back if that failed', async () => {
    const saves = saving();
    const told: string[] = [];
    const tell = {
        onSaved: () => void told.push('saved'),
        onFailed: () => void told.push('failed'),
    };

    saves.remove(card, tell);
    expect(waiting).toEqual([{ id: 7, status: null }]);
    await Bun.sleep(1);
    await finish(0);
    expect(waiting).toEqual([]);

    saves.remove(card, tell);
    await Bun.sleep(1);
    await answer(1);
    expect(told).toEqual(['failed', 'saved']);
});
