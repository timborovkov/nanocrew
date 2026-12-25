import { router } from '@inertiajs/react';
import { useEffect, useState } from 'react';

import { inBackground, inTurn, orSay } from '@/lib/saves';
import { asSaved, problemOf, TASK_PROPS } from '@/lib/tasks';
import type {
    TaskCard,
    TaskDetail,
    TaskEdit,
    TaskMove,
    TaskStatus,
    TextDraft,
    WaitingMove,
} from '@/lib/tasks';

/** What the server said last. */
export interface Shown {
    tasks: readonly TaskCard[];
    /** The one that's open. */
    open: TaskDetail | null;
    /** What they moved last themselves. */
    moved: TaskMove | null;
}

/** Texts someone typed over the ones of a task. */
export type TextDrafts = Partial<Record<TextPart, TextDraft>>;

type TextPart = 'title' | 'description';

/** Saves tasks one after another. Moves show at once, also while they wait. */
export function useTaskSaves(shown: Shown) {
    const [problem, setProblem] = useState<string>();
    const [moves, setMoves] = useState<readonly WaitingMove[]>([]);
    const [page] = useState(() => startSaves(setProblem, setMoves));

    useEffect(() => {
        page.look(shown);
    }, [page, shown]);

    return { problem, moves, ...page.saves };
}

/** Saves that go by what the page showed when it last had them look, which it does before anyone can save. */
function startSaves(
    onProblem: (problem: string | undefined) => void,
    onMoves: (moves: readonly WaitingMove[]) => void,
) {
    let now: Shown = { tasks: [], open: null, moved: null };

    return {
        look: (shown: Shown) => {
            now = shown;
        },
        saves: createTaskSaves(() => now, onProblem, onMoves),
    };
}

export function createTaskSaves(
    shown: () => Shown,
    onProblem: (problem: string | undefined) => void,
    onMoves: (moves: readonly WaitingMove[]) => void,
) {
    let moves: readonly WaitingMove[] = [];
    const texts = new Set<WaitingText>();

    function send(
        start: (visit: Visit) => void,
        onSaved?: Visit['onSuccess'],
        move?: WaitingMove,
        isStillMeant = () => true,
    ) {
        if (move) {
            moves = [...moves, move];
            onMoves(moves);
        }

        inTurn((done) => {
            if (!isStillMeant()) {
                done();

                return;
            }

            start({
                ...inBackground,
                only: TASK_PROPS,
                // They may have gone on to another task by the time it's answered...
                preserveUrl: true,
                ...orSay(onProblem),
                onStart: () => onProblem(undefined),
                onSuccess: onSaved,
                onError: (errors) => {
                    onProblem(problemOf(errors));
                    // Show what's there now, to look at before trying again...
                    router.reload({ only: TASK_PROPS });
                },
                onFinish: () => {
                    if (move) {
                        moves = moves.filter((one) => one !== move);
                        onMoves(moves);
                    }

                    done();
                },
            });
        });
    }

    // The one on screen by then, because the saves before it changed that...
    const versionOf = (task: TaskCard) =>
        shown().tasks.find(({ id }) => id === task.id)?.version ?? task.version;
    const patch = (
        task: TaskCard,
        edit: TaskEdit,
        { onSuccess, ...visit }: Visit,
        version = versionOf(task),
    ) =>
        router.patch(
            `/tasks/${task.id}`,
            { ...edit, version },
            {
                ...visit,
                onSuccess: (page) => {
                    for (const text of texts) {
                        if (text.task === task.id && text.version === version) {
                            text.version += 1;
                        }
                    }

                    return onSuccess?.(page);
                },
            },
        );

    return {
        /** `onSaved` gets their move, unless someone else had put it there already. */
        change: (
            task: TaskCard,
            edit: TaskEdit,
            onSaved?: (move: TaskMove | undefined) => void,
        ) => {
            let before: number | undefined;

            send(
                (visit) => {
                    before = shown().moved?.id;
                    patch(task, edit, visit);
                },
                ({ props }) => {
                    const moved = props.moved as TaskMove | null | undefined;
                    const isTheirs = moved?.task_id === task.id && moved.id !== before;

                    onSaved?.(isTheirs ? moved : undefined);
                },
                edit.status && { id: task.id, status: edit.status },
            );
        },
        /**
         * Save texts, unless someone else changed the same ones before it's their turn. Then the
         * page shows both, and nothing is lost. With another task open by then, the server tells.
         */
        write: (task: TaskDetail, drafts: TextDrafts, onSaved?: () => void) => {
            const parts = (['title', 'description'] as const).filter((part) => drafts[part]);
            const text = (part: TextPart) => drafts[part]?.value ?? '';
            const known = (part: TextPart) => [task[part], drafts[part]?.base ?? task[part]];
            const mine = {
                task: task.id,
                version: task.version,
                known: { title: known('title'), description: known('description') },
            };

            texts.add(mine);
            send(
                (visit) => {
                    const isOpen = shown().open?.id === task.id;
                    const edit = Object.fromEntries(parts.map((part) => [part, text(part)]));

                    patch(task, edit, visit, isOpen ? undefined : mine.version);
                },
                () => {
                    // Whatever they typed on top of this knows it...
                    for (const other of texts) {
                        if (other.task === task.id) {
                            parts.forEach((part) =>
                                other.known[part].push(asSaved(part, text(part))),
                            );
                        }
                    }

                    onSaved?.();
                },
                undefined,
                () => {
                    const { open } = shown();

                    texts.delete(mine);

                    return (
                        open?.id !== task.id ||
                        parts.every((part) => mine.known[part].includes(open[part]))
                    );
                },
            );
        },
        /** Undo a move. Only the server knows whether it's still the last one. */
        takeBack: ({ id, task_id }: TaskMove, status: TaskStatus, onSaved?: () => void) =>
            send((visit) => router.delete(`/moves/${id}`, visit), onSaved, { id: task_id, status }),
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

/** A text that waits for its turn. */
interface WaitingText {
    task: number;
    /** The one they saw, with what they saved themselves since. */
    version: number;
    /** What each part may replace, because whoever typed it saw that or wrote it. */
    known: Record<TextPart, string[]>;
}

export type TaskSaves = ReturnType<typeof useTaskSaves>;

type Visit = NonNullable<Parameters<typeof router.post>[2]>;
