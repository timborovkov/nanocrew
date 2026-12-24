import { router } from '@inertiajs/react';
import { useSyncExternalStore } from 'react';

const AGAIN = 5000;
const PATIENCE = 10_000;

let isReachable = true;
let isAsking = false;
let timer: ReturnType<typeof setTimeout> | undefined;
const listeners = new Set<() => void>();

/** Look once something hints that the server can't be reached. Called once, before the first page. */
export function watchConnection(): void {
    const look = () => void checkConnection();

    window.addEventListener('offline', look);
    window.addEventListener('online', look);
    router.on('networkError', (event) => {
        // Nothing to report, because the line above the page says it...
        event.preventDefault();
        look();
    });
}

/** Ask the server, and keep asking until it answers. What the browser says about it is often wrong. */
export async function checkConnection(): Promise<void> {
    if (isAsking) {
        return;
    }

    isAsking = true;
    clearTimeout(timer);

    const answers = await fetch('/up', {
        cache: 'no-store',
        signal: AbortSignal.timeout(PATIENCE),
    }).then(
        ({ ok }) => ok,
        () => false,
    );

    isAsking = false;

    if (!answers) {
        timer = setTimeout(() => void checkConnection(), AGAIN);
    }

    if (answers !== isReachable) {
        isReachable = answers;
        listeners.forEach((listener) => listener());
    }
}

export function canReach(): boolean {
    return isReachable;
}

export function useReachable(): boolean {
    return useSyncExternalStore(
        (listener) => {
            listeners.add(listener);

            return () => listeners.delete(listener);
        },
        canReach,
        () => true,
    );
}
