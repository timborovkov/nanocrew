import { useSyncExternalStore } from 'react';

import { NOT_SAVED, orSay } from '@/lib/saves';

export interface Said {
    text: string;
    isProblem?: boolean;
    offer?: { label: string; onTake: () => void };
}

let last: (Said & { id: number }) | undefined;
let count = 0;
const listeners = new Set<() => void>();

function show(next: typeof last): void {
    last = next;
    listeners.forEach((listener) => listener());
}

/**
 * Say what just happened, where nothing on the page does. What someone can still see, or has to fix in a
 * form, is said there instead.
 */
export function say(said: Said): void {
    count += 1;
    show({ ...said, id: count });
}

export function hush(): void {
    show(undefined);
}

export function readSaid(): typeof last {
    return last;
}

/** What was said last, as long as it shows. */
export function useSaid(): typeof last {
    return useSyncExternalStore(
        (listener) => {
            listeners.add(listener);

            return () => listeners.delete(listener);
        },
        readSaid,
        () => undefined,
    );
}

const sayProblem = (text: string) => say({ text, isProblem: true });

/** Options for a save by itself that has no place on the page to say that it failed. */
export const orToast = {
    ...orSay(sayProblem),
    onError: (errors: Record<string, string>) => sayProblem(Object.values(errors)[0] ?? NOT_SAVED),
};
