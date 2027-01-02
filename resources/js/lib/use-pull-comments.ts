import { router } from '@inertiajs/react';
import { useRef, useState } from 'react';

import { keepPullDraft, NOTHING, placed, readPullDraft, sendComments } from '@/lib/pull-comments';
import type { Doubt, Lines, Placed, PullDraft } from '@/lib/pull-comments';
import { formKey } from '@/lib/records';
import type { Changes, PullRequest } from '@/lib/types';

/** Everything about what someone says about the lines of a pull request, until it's sent. */
export interface PullCommentsState {
    comments: Placed[];
    /** What's in the field. */
    text: string;
    /** What that's about, if it isn't all of it. */
    current: { about?: Lines } & Pick<Placed, 'rows'>;
    isOpen: boolean;
    /** Counts up each time the field should get the focus. */
    started: number;
    /** The comment whose lines someone wants to see. `round` counts up each time. */
    wanted?: { key: string; round: number };
    isSending: boolean;
    doubt?: Doubt;
    problem?: string;
    onOpen: (isOpen: boolean) => void;
    /** Start a comment about these. With a finger it doesn't go to the field, so they can add more lines first. */
    onPick: (about: Lines, focuses: boolean) => void;
    onAll: () => void;
    onText: (text: string) => void;
    onAdd: () => void;
    onChange: (key: string, text: string) => void;
    onRemove: (key: string) => void;
    onShow: (key: string) => void;
    onSend: (ways?: { anyway: boolean }) => void;
    /** They look at the new changes now. */
    onSeen: () => void;
}

interface Options {
    pull: PullRequest;
    /** The group it's open in, if it isn't the nano's own chat. */
    group?: number;
    changes: Changes | 'failed' | undefined;
    onSent: () => void;
}

export function usePullComments({ pull, group, changes, onSent }: Options): PullCommentsState {
    const [draft, setDraft] = useState(() => readPullDraft(pull.id));
    const [isOpen, setOpen] = useState(draft !== NOTHING);
    const [started, setStarted] = useState(0);
    const [wanted, setWanted] = useState<PullCommentsState['wanted']>();
    const [isSending, setSending] = useState(false);
    const [doubt, setDoubt] = useState<Doubt>();
    const [problem, setProblem] = useState<string>();
    /** Where they were when they began to write, so the keyboard goes on from there. */
    const from = useRef<Element>(null);
    const files = changes !== undefined && changes !== 'failed' && changes.kind === 'files';
    const find = <T extends { about?: Lines }>(comment: T) =>
        files ? placed(comment, changes) : comment;
    const comments = draft.comments.map(find);
    const head = files ? changes.head : undefined;
    const hasChanged = Boolean(head && pull.head && head !== pull.head);

    function change(next: PullDraft) {
        setDraft(next);
        keepPullDraft(pull.id, next);
    }

    function goBack() {
        if (from.current instanceof HTMLElement && from.current.isConnected) {
            from.current.focus({ preventScroll: true });
        }
    }

    /** With what's in the field, because they'd miss it otherwise. */
    function withCurrent(): PullDraft {
        const { text, about } = draft;

        return text.trim()
            ? {
                  comments: [...draft.comments, { key: formKey(), text: text.trim(), about }],
                  text: '',
              }
            : draft;
    }

    function send(anyway: boolean) {
        const all = withCurrent();
        change(all);

        if (hasChanged && !anyway) {
            setDoubt({ kind: 'changed' });

            return;
        }

        const known = head ?? all.comments.find(({ about }) => about)?.about?.commit;
        const latest = doubt?.kind === 'unknown' ? undefined : (pull.head ?? known);

        setSending(true);
        sendComments(pull, group, all.comments.map(find), anyway ? latest : known, {
            onSent: () => {
                change(NOTHING);
                setDoubt(undefined);
                setOpen(false);
                onSent();
            },
            onDoubt: (next) => {
                setDoubt(next);
                // A refusal brings no props, and only the latest commit can go along with "Send anyway"...
                router.reload({ only: ['pull'] });
            },
            onProblem: setProblem,
            onFinish: () => setSending(false),
        });
    }

    return {
        comments,
        text: draft.text,
        current: find({ about: draft.about }),
        isOpen,
        started,
        wanted,
        isSending,
        // That it changed is known then, also where GitHub didn't answer just now...
        doubt: hasChanged ? { kind: 'changed' } : doubt,
        problem,
        onOpen: (next) => {
            setOpen(next);

            if (!next) {
                // What they wrote stays with its lines...
                change(draft.text.trim() ? draft : { ...draft, about: undefined });
                goBack();
            }
        },
        onPick: (about, focuses) => {
            from.current = document.activeElement;
            change({ ...draft, about });
            setOpen(true);

            if (focuses) {
                setStarted(started + 1);
            }
        },
        onAll: () => change({ ...draft, about: undefined }),
        onText: (text) => change({ ...draft, text }),
        onAdd: () => {
            if (draft.about) {
                goBack();
            }

            change(withCurrent());
        },
        onChange: (key, text) =>
            change({
                ...draft,
                comments: draft.comments.map((one) => (one.key === key ? { ...one, text } : one)),
            }),
        onRemove: (key) =>
            change({ ...draft, comments: draft.comments.filter((one) => one.key !== key) }),
        onShow: (key) => setWanted({ key, round: (wanted?.round ?? 0) + 1 }),
        onSend: (ways) => send(ways?.anyway ?? false),
        onSeen: () => setDoubt(undefined),
    };
}
