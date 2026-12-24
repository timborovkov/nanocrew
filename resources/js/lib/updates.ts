import { router } from '@inertiajs/react';
import { useSyncExternalStore } from 'react';

import { holdsFiles } from '@/lib/drafts';
import { keep, kept } from '@/lib/kept';

/** When this tab last loaded a new version by itself. */
const NAME = 'updated-at';

/** Two servers with different versions, during a deploy, mustn't keep a page loading. */
const PAUSE = 60_000;

const typed = new WeakSet<EventTarget>();
const listeners = new Set<() => void>();
let isOld = false;

/**
 * Move on to a new version of the app. Called once, before the first page.
 *
 * A visit someone makes loads it by itself. But a page that only follows what happens would get
 * nothing new from then on, so this loads it again, unless they're in the middle of something.
 */
export function watchVersion(): void {
    document.addEventListener('input', ({ target }) => target && typed.add(target), true);

    router.on('location', ({ detail: { url, versionChange } }) => {
        if (versionChange && url.pathname === window.location.pathname) {
            // Whatever was being sent is over by then...
            setTimeout(renew);
        }
    });

    // A part of the page that only loads when it's needed may be gone. The answer says if it's that...
    window.addEventListener('vite:preloadError', () => {
        if (navigator.onLine) {
            router.reload({ only: ['userId'] });
        }
    });
}

function renew(): void {
    if (isBusy() || !isDue(Date.now(), kept('sessionStorage', NAME))) {
        isOld = true;
        listeners.forEach((listener) => listener());

        return;
    }

    keep('sessionStorage', NAME, String(Date.now()));
    window.location.reload();
}

export function isDue(now: number, last: string | null): boolean {
    return now - Number(last ?? 0) > PAUSE;
}

/** Whether loading the page again would take something from them. */
function isBusy(): boolean {
    const fields = document.querySelectorAll<HTMLInputElement>('input, textarea');

    return (
        holdsFiles() ||
        document.querySelector('[role=dialog], [role=alertdialog]') !== null ||
        [...fields].some((field) => typed.has(field) && field.value !== '')
    );
}

/** Whether there's a new version that waits for them. */
export function useIsOld(): boolean {
    return useSyncExternalStore(
        (listener) => {
            listeners.add(listener);

            return () => listeners.delete(listener);
        },
        () => isOld,
        () => false,
    );
}
