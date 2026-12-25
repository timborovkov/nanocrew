import { router } from '@inertiajs/react';

import { orSay } from '@/lib/saves';
import type { Queue, QueuedMessage } from '@/lib/types';

/** What happens to what's queued. `who` works on it: a nano's name, or everyone in a group. */
export function queueStatus({ paused, problem, asker, messages }: Queue, who: string): string {
    if (problem) {
        return problem;
    }

    if (paused === 'stopped') {
        return 'Paused after a stop';
    }

    if (paused === 'failed') {
        return 'Paused after a problem';
    }

    if (asker) {
        return messages.length === 1
            ? `Goes once you’ve answered ${asker}`
            : `One by one, once you’ve answered ${asker}`;
    }

    return messages.length === 1 ? `Goes when ${who} is done` : `One by one, when ${who} is done`;
}

/** What a message comes with, in a few words. */
export function filesOf({ files }: QueuedMessage): string | undefined {
    const [first] = files;

    return first && (files.length === 1 ? first.name : `${files.length} files`);
}

/** How many rows are above a point, from where the middle of each is. */
export function gapAt(middles: number[], y: number): number {
    return middles.filter((middle) => middle < y).length;
}

/** What a message comes behind once it's dropped there. Null is first, and nothing says it stays. */
export function behind(ids: number[], id: number, gap: number): number | null | undefined {
    const at = ids.indexOf(id);

    return at === -1 || gap === at || gap === at + 1 ? undefined : (ids[gap - 1] ?? null);
}

/** The messages with one behind another, or first. */
export function moved(
    messages: QueuedMessage[],
    id: number,
    after: number | null,
): QueuedMessage[] {
    const one = messages.filter((message) => message.id === id);
    const others = messages.filter((message) => message.id !== id);

    return others.toSpliced(others.findIndex((message) => message.id === after) + 1, 0, ...one);
}

/** The message that one comes after once it has moved one place. Null puts it first. */
export function neighbour(
    messages: QueuedMessage[],
    id: number,
    direction: 'up' | 'down',
): number | null | undefined {
    const at = messages.findIndex((message) => message.id === id);

    if (direction === 'down') {
        return messages[at + 1]?.id;
    }

    return at < 1 ? undefined : (messages[at - 2]?.id ?? null);
}

type Say = (problem: string | undefined) => void;

/** It may have gone, or been deleted elsewhere. */
const GONE = 'That message isn’t queued any more.';

function options(say: Say, onSuccess?: () => void) {
    const { onNetworkError, onHttpException } = orSay(say);

    return {
        // Async, or it would cancel a message that's on its way...
        async: true,
        preserveScroll: true,
        preserveState: true,
        onStart: () => say(undefined),
        onError: (errors: Record<string, string>) => say(Object.values(errors)[0]),
        onSuccess,
        onNetworkError,
        onHttpException: ({ status }: { status: number }) => {
            if (status !== 404) {
                return onHttpException();
            }

            say(GONE);

            return false;
        },
    };
}

const address = (id: number) => `/queued-messages/${id}`;

export function changeQueued(id: number, text: string, say: Say, onSaved: () => void): void {
    router.patch(address(id), { message: text }, options(say, onSaved));
}

export function moveQueued(id: number, after: number | null, say: Say): void {
    router.put(
        `${address(id)}/place`,
        { after },
        {
            ...options(say),
            optimistic: (props: Record<string, unknown>) => {
                const chat = props.chat as { queue: Queue };
                const messages = moved(chat.queue.messages, id, after);

                return { chat: { ...chat, queue: { ...chat.queue, messages } } };
            },
        },
    );
}

// The ones that are being sent or deleted, because a second click would find them gone...
const leaving = new Set<number>();

function leave(id: number, say: Say, onGone: () => void) {
    leaving.add(id);

    return { ...options(say, onGone), onFinish: () => leaving.delete(id) };
}

export function sendQueued(id: number, say: Say, onGone: () => void): void {
    if (!leaving.has(id)) {
        router.post(`${address(id)}/send`, {}, leave(id, say, onGone));
    }
}

export function deleteQueued(id: number, say: Say, onGone: () => void): void {
    if (!leaving.has(id)) {
        router.delete(address(id), leave(id, say, onGone));
    }
}

/** Let a paused queue go on. `chat` is its address, such as `/nanos/1`. */
export function resumeQueue(chat: string, say: Say, onDone: () => void): void {
    router.post(`${chat}/queue`, {}, options(say, onDone));
}
