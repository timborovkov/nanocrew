import { router } from '@inertiajs/react';
import { useEffect, useRef, useState } from 'react';

import { inBackground, inTurn, orSay } from '@/lib/saves';
import { problemOf, TASK_PROPS } from '@/lib/tasks';
import type { TaskCard, TaskEdit } from '@/lib/tasks';

/** Saves tasks one after another, each with the version that's on screen by then. */
export function useTaskSaves(shown: readonly TaskCard[]) {
    const [problem, setProblem] = useState<string>();
    const versions = useRef<ReadonlyMap<number, number>>(new Map());

    useEffect(() => {
        versions.current = new Map(shown.map(({ id, version }) => [id, version]));
    }, [shown]);

    function send(start: (visit: Visit) => void, onSaved?: () => void) {
        inTurn((done) =>
            start({
                ...inBackground,
                only: TASK_PROPS,
                ...orSay(setProblem),
                onStart: () => setProblem(undefined),
                onSuccess: onSaved,
                onError: (errors) => {
                    setProblem(problemOf(errors));
                    // Show what's there now, to look at before trying again...
                    router.reload({ only: TASK_PROPS });
                },
                onFinish: done,
            }),
        );
    }

    const versionOf = (task: TaskCard) => versions.current.get(task.id) ?? task.version;

    return {
        problem,
        change: (task: TaskCard, edit: TaskEdit, onSaved?: () => void) =>
            send(
                (visit) =>
                    router.patch(`/tasks/${task.id}`, { ...edit, version: versionOf(task) }, visit),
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

export type TaskSaves = ReturnType<typeof useTaskSaves>;

type Visit = NonNullable<Parameters<typeof router.post>[2]>;
