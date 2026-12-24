import type { PageProps } from '@inertiajs/core';
import { router } from '@inertiajs/react';
import { useEffect, useRef, useState } from 'react';

import { inBackground, inTurn, orSay } from '@/lib/saves';
import { moveTask, problemOf, TASK_PROPS } from '@/lib/tasks';
import type { TaskBoard, TaskCard, TaskEdit } from '@/lib/tasks';

/** Saves tasks one after another, each with the version that's on screen by then. */
export function useTaskSaves(shown: readonly TaskCard[]) {
    const [problem, setProblem] = useState<string>();
    const versions = useRef<ReadonlyMap<number, number>>(new Map());
    const [saves] = useState(() => createTaskSaves((id) => versions.current.get(id), setProblem));

    useEffect(() => {
        versions.current = new Map(shown.map(({ id, version }) => [id, version]));
    }, [shown]);

    return { problem, ...saves };
}

export function createTaskSaves(
    shownVersion: (id: number) => number | undefined,
    onProblem: (problem: string | undefined) => void,
) {
    function send(start: (visit: Visit) => void, onSaved?: () => void) {
        inTurn((done) =>
            start({
                ...inBackground,
                only: TASK_PROPS,
                ...orSay(onProblem),
                onStart: () => onProblem(undefined),
                onSuccess: onSaved,
                onError: (errors) => {
                    onProblem(problemOf(errors));
                    // Show what's there now, to look at before trying again...
                    router.reload({ only: TASK_PROPS });
                },
                onFinish: done,
            }),
        );
    }

    const versionOf = (task: TaskCard) => shownVersion(task.id) ?? task.version;

    return {
        change: (task: TaskCard, edit: TaskEdit, onSaved?: () => void) =>
            send(
                (visit) =>
                    router.patch(
                        `/tasks/${task.id}`,
                        { ...edit, version: versionOf(task) },
                        { ...visit, optimistic: (props) => movedIn(props, task, edit) },
                    ),
                onSaved,
            ),
        remove: (task: TaskCard, onSaved?: () => void) =>
            send(
                (visit) =>
                    router.delete(`/tasks/${task.id}`, {
                        ...visit,
                        data: { version: versionOf(task) },
                    }),
                onSaved,
            ),
        restore: (id: number, onSaved?: () => void) =>
            send((visit) => router.post(`/tasks/${id}/restore`, {}, visit), onSaved),
        removeComment: (id: number) => send((visit) => router.delete(`/comments/${id}`, visit)),
    };
}

/** A card that was moved is there at once, and goes back if that didn't work. */
function movedIn(props: PageProps, task: TaskCard, { status }: TaskEdit) {
    const board = props.board as TaskBoard | undefined;

    return board && status && { board: moveTask(board, task.id, status) };
}

export type TaskSaves = ReturnType<typeof useTaskSaves>;

type Visit = NonNullable<Parameters<typeof router.post>[2]>;
