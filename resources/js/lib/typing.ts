/** When someone last changed a text, anywhere on the page. */
let last = -Infinity;

/** Called once, before the first page. */
export function watchTyping(page: EventTarget = document): void {
    page.addEventListener(
        'input',
        () => {
            last = performance.now();
        },
        { capture: true, passive: true },
    );
}

/**
 * Runs something once nobody has typed for `pause` milliseconds, or after `longest` all the same. Work that
 * takes long goes here, because no letter shows up until it's done. Returns how to call it off.
 */
export function whenQuiet(run: () => void, pause: number, longest = Infinity): () => void {
    const start = performance.now();
    let timer: ReturnType<typeof setTimeout> | undefined;

    const look = () => {
        const now = performance.now();
        const wait = Math.min(last + pause - now, start + longest - now);

        if (wait > 0) {
            timer = setTimeout(look, wait);
        } else {
            run();
        }
    };

    timer = setTimeout(look);

    return () => clearTimeout(timer);
}

/** A page that's always at something, such as a reply, still gets on with it after this long. */
const LONGEST_WAIT = 200;

/** Not every browser says when it has nothing to do. */
export function whenIdle(run: () => void): () => void {
    if (typeof requestIdleCallback === 'undefined') {
        const timer = setTimeout(run);

        return () => clearTimeout(timer);
    }

    const request = requestIdleCallback(run, { timeout: LONGEST_WAIT });

    return () => cancelIdleCallback(request);
}
