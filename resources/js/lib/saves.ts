let last: Promise<void> = Promise.resolve();

/**
 * For saves that happen by themselves. A normal visit cancels the one before it, and leaving the
 * page cancels a background one, unless it's optimistic.
 */
export const inBackground = {
    preserveScroll: true,
    preserveState: true,
    async: true,
    optimistic: () => undefined,
};

/** Options for a visit that has to say so when it never reached the server. */
export function ifOffline(tell: (reason: string) => void) {
    return {
        onNetworkError: () => {
            tell('That didn’t go through. Check your connection and try again.');

            return false;
        },
    };
}

/**
 * Start a save once the ones before it are done, so the answers come back in order and each save
 * knows what the last one changed. `start` gets a function to call when it's done.
 */
export function inTurn(start: (done: () => void) => void): void {
    const run = () => new Promise<void>(start);

    last = last.then(run, run);
}

/** What to say when a save got no answer, or one that makes no sense. */
export const NOT_SAVED = 'That didn’t save. Check your connection and try again.';

/**
 * Options for a visit that has to say so when it fails, because the page goes back to what it was
 * and that's easy to miss.
 */
export function orSay(say: (problem: string) => void) {
    return {
        onNetworkError: () => {
            say(NOT_SAVED);

            return false;
        },
        onHttpException: () => {
            say(NOT_SAVED);

            return false;
        },
    };
}
