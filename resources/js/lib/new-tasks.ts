import { router } from '@inertiajs/react';
import { useSyncExternalStore } from 'react';

import { formKey } from '@/lib/records';
import { inBackground, inTurn, orSay } from '@/lib/saves';
import { problemOf, TASK_PROPS } from '@/lib/tasks';
import type { TaskBoard, TaskStatus } from '@/lib/tasks';

/** A task that isn't on the server yet, as far as this page knows. */
export interface NewTask {
    /** The same when it's tried again, so what got lost on the way back isn't added twice. */
    key: string;
    title: string;
    status: TaskStatus;
    /** Why it wasn't added. Without this, it's on its way. */
    problem?: string;
}

type OnAdded = (title: string, board: TaskBoard) => void;

const NONE: readonly NewTask[] = [];

// Kept outside the page, by person and space, so they survive a look at something else...
const boards = new Map<string, readonly NewTask[]>();
const listeners = new Set<() => void>();

function subscribe(listener: () => void): () => void {
    listeners.add(listener);

    return () => listeners.delete(listener);
}

export function readNew(place: string): readonly NewTask[] {
    return boards.get(place) ?? NONE;
}

function write(place: string, tasks: readonly NewTask[]): void {
    boards.set(place, tasks);
    listeners.forEach((listener) => listener());

    const isWaiting = [...boards.values()].some((board) => board.length > 0);

    // Leaving the page for good would lose them...
    if (isWaiting) {
        window.addEventListener('beforeunload', stay);
    } else {
        window.removeEventListener('beforeunload', stay);
    }
}

// Only for this. With one that others use too, either would take away the other's...
function stay(event: BeforeUnloadEvent): void {
    event.preventDefault();
}

function without(place: string, key: string): NewTask[] {
    return readNew(place).filter((task) => task.key !== key);
}

export function addTask(place: string, space: number, task: NewTask, onAdded: OnAdded): void {
    const { key, title, status } = task;
    const fail = (problem: string | undefined, next = key) =>
        write(
            place,
            readNew(place).map((one) =>
                one.key === key
                    ? { key: next, title, status, problem: problem ?? 'It wasn’t added.' }
                    : one,
            ),
        );

    write(place, [...readNew(place).filter((one) => one.key !== key), { key, title, status }]);
    inTurn((done) =>
        router.post(
            `/spaces/${space}/tasks`,
            { title, status, key },
            {
                ...inBackground,
                only: TASK_PROPS,
                ...orSay(fail),
                onSuccess: ({ props }) => {
                    write(place, without(place, key));
                    onAdded(title, props.board as TaskBoard);
                },
                // It's there now if it was added already, so the next time they mean one more...
                onError: (errors) => fail(problemOf(errors), 'added' in errors ? formKey() : key),
                onFinish: done,
            },
        ),
    );
}

/** Adds tasks to a space one after another, and keeps those that didn't get there. */
export function useNewTasks(space: number, person: number, onAdded: OnAdded) {
    const place = `${person}-${space}`;
    const tasks = useSyncExternalStore(subscribe, () => readNew(place));
    const failed = tasks.filter(({ problem }) => problem !== undefined);

    return {
        failed,
        /** On their way to the server. */
        coming: tasks.filter(({ problem }) => problem === undefined),
        add: (title: string, status: TaskStatus) =>
            addTask(place, space, { key: formKey(), title, status }, onAdded),
        retry: () => failed.forEach((task) => addTask(place, space, task, onAdded)),
        discard: () =>
            write(
                place,
                tasks.filter(({ problem }) => problem === undefined),
            ),
    };
}
