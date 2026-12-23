import { useSyncExternalStore } from 'react';

import { keep, kept } from '@/lib/kept';

const NAME = 'tool-calls';
const listeners = new Set<() => void>();

function read(): boolean {
    return kept('localStorage', NAME) !== 'shown';
}

function notify(): void {
    listeners.forEach((listener) => listener());
}

function subscribe(listener: () => void): () => void {
    listeners.add(listener);
    window.addEventListener('storage', notify);

    return () => {
        listeners.delete(listener);

        if (listeners.size === 0) {
            window.removeEventListener('storage', notify);
        }
    };
}

/** Whether chats fold what a nano did into one line. Saved in this browser, like the theme. */
export function useFolding(): [boolean, (folds: boolean) => void] {
    const folds = useSyncExternalStore(subscribe, read, () => true);

    return [
        folds,
        (choice) => {
            keep('localStorage', NAME, choice ? 'folded' : 'shown');
            notify();
        },
    ];
}
