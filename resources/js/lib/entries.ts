import { router } from '@inertiajs/react';

import { entryIndex } from '@/lib/use-stay';

/** Which entry in the browser's history waits for the page that's on its way, if any does. */
let waiting: number | undefined;
/** Whether that one is being taken away again. */
let isDropping = false;

/**
 * Lets the next page take the entry that `makeEntry` made for it. Called once, after `guardTyping`, which
 * numbers the entries, and before Inertia listens to where the browser goes.
 */
export function shareEntries(): void {
    const { history } = window;
    const push = history.pushState.bind(history);
    const replace = history.replaceState.bind(history);

    history.pushState = (...entry) => {
        const isMade = isWaiting();

        waiting = undefined;

        if (isMade) {
            replace(...entry);
        } else {
            push(...entry);
        }
    };
    history.replaceState = (state, unused, url) => {
        // Another page took it already. What's only saved again leaves it as it is...
        if (url && new URL(url, location.href).pathname !== location.pathname) {
            waiting = undefined;
        }

        replace(state, unused, url);
    };

    window.addEventListener('popstate', (event) => {
        if (isDropping) {
            // The page is on screen already, and Inertia would call off what someone just pressed...
            event.stopImmediatePropagation();
            isDropping = false;
            waiting = undefined;
        }
    });

    // After an update, the whole page loads instead. That's an entry of its own, unless it takes this one...
    router.on('location', ({ detail: { url } }) => {
        if (!isWaiting() || url.pathname === location.pathname) {
            return true;
        }

        waiting = undefined;
        location.replace(url.href);

        return false;
    });
}

function isWaiting(): boolean {
    return waiting !== undefined && waiting === entryIndex();
}

/**
 * Make the entry for the page that's on its way now, before anything moves. An iPhone takes a picture of the
 * screen when an entry is made, and shows it under the page that a finger pulls back from the edge. Inertia
 * only makes one once the server answered, and by then the next page has already slid in.
 *
 * Until then it holds a copy of the page that's there.
 */
export function makeEntry(): void {
    if (isWaiting()) {
        return;
    }

    const before = entryIndex();

    try {
        window.history.pushState(window.history.state, '');
    } catch {
        // Browsers refuse after too many in a short time. The page makes its own when it comes...
        return;
    }

    const made = entryIndex();

    waiting = made === before ? undefined : made;
}

/** Take it away again if the page never came. */
export function dropEntry(): void {
    if (isWaiting() && !isDropping) {
        isDropping = true;
        window.history.back();
    }
}
