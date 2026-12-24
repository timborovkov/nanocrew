import { useSyncExternalStore } from 'react';

import { changeDraft } from '@/lib/drafts';
import { choose, pick, shrink } from '@/lib/files';

/** What a phone shared with the app. */
export interface Shared {
    text: string;
    files: File[];
}

/** The worker answers right away. If it doesn't, it's an older one or it broke. */
const PATIENCE = 3000;

/** What waits for someone to choose a chat. It stays while they look at other pages. */
let waiting: Shared | undefined;
const listeners = new Set<() => void>();

function change(next: Shared | undefined): void {
    waiting = next;
    listeners.forEach((listener) => listener());
}

function subscribe(listener: () => void): () => void {
    listeners.add(listener);

    return () => listeners.delete(listener);
}

export function useShared(): Shared | undefined {
    return useSyncExternalStore(subscribe, readShared, readShared);
}

export function readShared(): Shared | undefined {
    return waiting;
}

export async function receive({ text, files }: Shared): Promise<void> {
    // Shrink first, because a photo over the limit may fit afterwards...
    change({ text, files: await Promise.all(files.map(shrink)) });
}

/** Take it for a chat. It's there once, so tapping twice doesn't put it in two. */
export function claim(): Shared | undefined {
    const claimed = waiting;

    change(undefined);

    return claimed;
}

/** Nothing someone shared stays behind for the next person, here or with the worker. */
export function forgetShared(): void {
    change(undefined);
    globalThis.navigator?.serviceWorker?.controller?.postMessage('forget-shared');
}

/** Take it from the browser's worker, which then forgets it. */
export function takeShared(
    worker: Pick<ServiceWorker, 'postMessage'> | null | undefined,
    patience = PATIENCE,
): Promise<Shared | undefined> {
    if (!worker) {
        return Promise.resolve(undefined);
    }

    return new Promise((resolve) => {
        const { port1, port2 } = new MessageChannel();
        const end = (taken?: Shared) => {
            clearTimeout(timer);
            port1.close();
            resolve(taken);
        };
        const timer = setTimeout(end, patience);

        port1.addEventListener('message', ({ data }: MessageEvent<Shared | undefined>) =>
            end(data),
        );
        port1.start();
        worker.postMessage('take-shared', [port2]);
    });
}

/** Put it in a chat's message, after what's there. Only someone who presses Send sends it. */
export function fill(chat: string, { text, files }: Shared): void {
    changeDraft(chat, (draft) => {
        const chosen = choose(files, draft.picks.length);

        return {
            text: [draft.text, text].filter(Boolean).join('\n'),
            picks: [...draft.picks, ...chosen.files.map(pick)],
            problem: chosen.problem ?? draft.problem,
        };
    });
}
