import { entryIndex } from '@/lib/use-stay';

/** Which entry in the browser's history waits for the page that's on its way, if any does. */
let waiting: number | undefined;

/**
 * Lets the next page take the entry that `makeEntry` made for it. Called once, after `guardTyping`, which
 * numbers the entries.
 */
export function shareEntries(): void {
    const { history } = window;
    const push = history.pushState.bind(history);
    const replace = history.replaceState.bind(history);

    history.pushState = (...entry) => {
        const isMade = waiting !== undefined && waiting === entryIndex();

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
}

/**
 * Make the entry for the page that's on its way now, before anything moves. An iPhone takes a picture of the
 * screen when an entry is made, and shows it under the page that a finger pulls back from the edge. Inertia
 * only makes one once the server answered, and by then the next page has already slid in.
 *
 * Until then it holds a copy of the page that's there. If the next one never comes, the one after gets it.
 */
export function makeEntry(): void {
    if (waiting !== undefined && waiting === entryIndex()) {
        return;
    }

    window.history.pushState(window.history.state, '');
    waiting = entryIndex();
}
