import { router } from '@inertiajs/react';

/** Whoever the server last answered, in any tab. Empty for a guest. */
const NAME = 'person';

/**
 * Keep someone's pages from whoever uses this browser after them. Called once, before the first page.
 * Returns whether that page may be shown.
 *
 * Browsers can only encrypt what they keep for going back on HTTPS and localhost. On a plain http
 * address, an entry that isn't for whoever is here now is dropped, and its page is asked for again.
 */
export function guardGoingBack(): boolean {
    window.addEventListener('popstate', (event) => {
        if (isForSomeoneElse(event.state, lastPerson())) {
            event.stopImmediatePropagation();
            askAgain();
        }
    });
    // A page the browser had set aside comes back as it was, without asking anyone...
    window.addEventListener('pageshow', (event) => {
        if (event.persisted && isForSomeoneElse(window.history.state, lastPerson())) {
            askAgain();
        }
    });

    const wentBack = isBackOrForward();

    if (wentBack && isForSomeoneElse(window.history.state, lastPerson())) {
        askAgain();

        return false;
    }

    router.on('navigate', ({ detail: { page, type } }) => {
        // Only an answer from the server says who is here, and going back may show an old one...
        if (type === 'history' || (type === 'initial' && wentBack)) {
            return;
        }

        const person = personOf(page);

        if (person !== undefined) {
            remember(person);
        }
    });

    return true;
}

/** Whether a history entry holds a page of someone other than this person. */
export function isForSomeoneElse(state: unknown, person: string | null): boolean {
    const page = (state as { page?: unknown } | null)?.page;

    // One that's encrypted can't be read any more once they logged out...
    if (page instanceof ArrayBuffer) {
        return false;
    }

    const owner = personOf(page);

    return owner !== undefined && owner !== person;
}

/** Nobody in particular, for a page that's the same for everyone. */
function personOf(page: unknown): string | undefined {
    const id = (page as { props?: { userId?: number | null } } | undefined)?.props?.userId;

    return id === undefined ? undefined : String(id ?? '');
}

function askAgain(): void {
    window.history.replaceState(null, '');
    window.location.reload();
}

function isBackOrForward(): boolean {
    const [entry] = performance.getEntriesByType('navigation');

    return (entry as PerformanceNavigationTiming | undefined)?.type === 'back_forward';
}

// For a browser that keeps nothing.
let inThisTab: string | null = null;

function lastPerson(): string | null {
    try {
        return localStorage.getItem(NAME) ?? inThisTab;
    } catch {
        return inThisTab;
    }
}

function remember(person: string): void {
    inThisTab = person;

    try {
        localStorage.setItem(NAME, person);
    } catch {
        // Then this tab still knows...
    }
}
