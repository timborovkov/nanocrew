import { router } from '@inertiajs/react';

import { forgetDrafts } from '@/lib/drafts';
import { keep, kept } from '@/lib/kept';
import { forgetShared } from '@/lib/share';

/**
 * In the browser: whoever the server last answered, in any tab. Empty for a guest.
 * In a tab: the last person whose pages it had, also after they logged out. Inertia's key is theirs.
 */
const NAME = 'person';

/** Whose page is on screen. Empty for a guest, and missing on a page that's the same for everyone. */
let shown: string | undefined;

/** The page is on its way out, so nothing that still comes in counts. */
let leaving = false;

/**
 * Keep someone's pages from whoever uses this browser after them, in this tab or another. Called once,
 * before the first page. Returns whether that page may be shown.
 *
 * Browsers can only encrypt what they keep for going back on HTTPS and localhost, and only this tab
 * drops its key when someone logs out here. So this also looks at whose each page is.
 */
export function guardGoingBack(): boolean {
    window.addEventListener('popstate', (event) => {
        if (isForSomeoneElse(event.state, theirs(), lastPerson())) {
            event.stopImmediatePropagation();
            askAgain();
        }
    });
    // A page the browser had set aside comes back as it was, without asking anyone...
    window.addEventListener('pageshow', (event) => {
        if (event.persisted && leaving) {
            // They went away before it had loaded again...
            window.location.reload();
        } else if (
            event.persisted &&
            isForSomeoneElse(window.history.state, theirs(), lastPerson())
        ) {
            askAgain();
        }
    });

    const wentBack = isBackOrForward();
    const first = firstPerson();

    // Without an entry, it shows the page itself, which may be an old copy...
    if (
        wentBack &&
        (isForSomeoneElse(window.history.state, theirs(), lastPerson()) || isOldCopy(first))
    ) {
        askAgain();

        return false;
    }

    if (first !== undefined) {
        shown = first;

        if (mayBeAnother(first, theirs())) {
            forgetShared();
        }

        if (!wentBack && isNewHere(first, theirs())) {
            router.clearHistory();
            forgetDrafts();
        }

        if (!wentBack) {
            remember(first);
        }
    }

    // Before an answer is shown or saved...
    router.on('beforeUpdate', ({ detail: { page } }) => {
        const person = leaving ? undefined : personOf(page);

        if (person === undefined) {
            return;
        }

        if (isMixed(shown, person)) {
            // It may have only brought some props, next to someone else's. It stays theirs until it's gone...
            page.props.userId = Number(shown);
            leave();

            return;
        }

        if (mayBeAnother(person, theirs())) {
            forgetShared();
        }

        if (isNewHere(person, theirs())) {
            page.clearHistory = true;
            forgetDrafts();
        }

        remember(person);
    });
    router.on('navigate', ({ detail: { page } }) => {
        shown = personOf(page);

        if (shown === '') {
            // Something may have been shared while they were signing out...
            forgetShared();
        }
    });

    // Another tab heard about someone else. Only the server knows if that's still so, and asking it
    // leaves what someone is writing alone...
    window.addEventListener('storage', ({ key, newValue }) => {
        if (key === NAME && newValue !== null && shown && newValue !== shown && !leaving) {
            router.reload({ only: ['userId'] });
        }
    });

    return true;
}

/**
 * Whether a history entry holds a page of someone other than who is here now. What's encrypted doesn't
 * say, so that goes by whose pages this tab had.
 */
export function isForSomeoneElse(
    state: unknown,
    theirs: string | null,
    person: string | null,
): boolean {
    const page = (state as { page?: unknown } | null)?.page;

    if (page instanceof ArrayBuffer) {
        return (theirs ?? '') !== (person ?? '');
    }

    const owner = personOf(page);

    return owner !== undefined && owner !== person;
}

/** Whether an answer is for another person than the page on screen. Pages for guests hold nothing private. */
export function isMixed(shown: string | undefined, person: string): boolean {
    return Boolean(shown) && person !== '' && shown !== person;
}

/** Whether this tab had someone else's pages before. A guest may be the same person again soon. */
export function isNewHere(person: string, theirs: string | null): boolean {
    return person !== '' && Boolean(theirs) && person !== theirs;
}

/** Whether what was shared may be for someone else by now. Who shared it isn't known once they're out. */
export function mayBeAnother(person: string, theirs: string | null): boolean {
    return person === '' || isNewHere(person, theirs);
}

/** Nobody in particular, for a page that's the same for everyone. */
function personOf(page: unknown): string | undefined {
    const id = (page as { props?: { userId?: number | null } } | undefined)?.props?.userId;

    return id === undefined ? undefined : String(id ?? '');
}

/** Who the page itself was made for. */
function firstPerson(): string | undefined {
    const page = document.querySelector('script[data-page="app"]')?.textContent;

    return page ? personOf(JSON.parse(page)) : undefined;
}

function isOldCopy(first: string | undefined): boolean {
    const hasEntry = Boolean((window.history.state as { page?: unknown } | null)?.page);

    return !hasEntry && Boolean(first) && first !== lastPerson();
}

/** Whether the page on screen is someone's, and not one for a guest. */
export function isSignedIn(): boolean {
    return Boolean(shown);
}

function askAgain(): void {
    window.history.replaceState(null, '');
    leave();
}

/** Load the whole page again, and show nothing of this one until then, also if someone stops that. */
function leave(): void {
    const line = document.createElement('p');
    line.role = 'status';
    line.className = 'fixed inset-0 bg-background p-6 text-body text-foreground';
    line.textContent = 'Loading. Reload the page if this takes long.';

    leaving = true;
    document.body.style.display = 'none';
    document.documentElement.append(line);
    window.location.reload();
}

function isBackOrForward(): boolean {
    const [entry] = performance.getEntriesByType('navigation');

    return (entry as PerformanceNavigationTiming | undefined)?.type === 'back_forward';
}

function lastPerson(): string | null {
    return kept('localStorage', NAME) ?? shown ?? null;
}

function theirs(): string | null {
    return kept('sessionStorage', NAME);
}

function remember(person: string): void {
    if (kept('localStorage', NAME) !== person) {
        keep('localStorage', NAME, person);
    }

    if (person !== '') {
        keep('sessionStorage', NAME, person);
    }
}
