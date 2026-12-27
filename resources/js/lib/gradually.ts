import { useEffect, useState } from 'react';

/** About two screens of them. */
const FIRST = 30;

/** Few enough that a key pressed just then hardly waits, and enough to be done soon. */
const STEP = 10;

/** How long someone has to stop typing before more is drawn. */
const PAUSE = 500;

/** A page that's always at something, such as a reply, still gets on with it after this long. */
const LONGEST_WAIT = 200;

/**
 * The lines of a chat, only the latest at first. The rest follows right after, out of sight, so a long
 * chat opens as fast as a short one. It waits while someone types.
 *
 * It's a few lines at a time, each time for good. As one piece of work that React may put off, it would
 * begin anew with every key and every word of a reply, and never be done while one is being written.
 */
export function useGradually<Line>(lines: Line[]): Line[] {
    const [left, setLeft] = useState(() => leftOf(lines.length));

    useEffect(() => (left > 0 ? whenQuiet(() => setLeft(fewerLeft), document) : undefined), [left]);

    return left > 0 ? lines.slice(leftOf(lines.length, left)) : lines;
}

/** Runs something once nobody has typed for a moment. Returns how to call it off. */
export function whenQuiet(run: () => void, page: EventTarget, pause = PAUSE): () => void {
    let timer: ReturnType<typeof setTimeout> | undefined;
    let cancel: (() => void) | undefined;

    const wait = (time: number) => {
        clearTimeout(timer);
        cancel?.();
        timer = setTimeout(() => {
            cancel = whenIdle(run);
        }, time);
    };
    const onInput = () => {
        lastInput = performance.now();
        wait(pause);
    };

    page.addEventListener('input', onInput, true);
    // They may have typed since the last step, or be in the middle of a word...
    wait(Math.max(0, lastInput + pause - performance.now()));

    return () => {
        page.removeEventListener('input', onInput, true);
        clearTimeout(timer);
        cancel?.();
    };
}

/** When someone last typed while something waited. */
let lastInput = -Infinity;

/** Not every browser says when it has nothing to do. */
function whenIdle(run: () => void): () => void {
    if (typeof requestIdleCallback === 'undefined') {
        const timer = setTimeout(run);

        return () => clearTimeout(timer);
    }

    const request = requestIdleCallback(run, { timeout: LONGEST_WAIT });

    return () => cancelIdleCallback(request);
}

/** How many of the oldest lines still have to wait. The latest never do, also once there are fewer lines. */
export function leftOf(lines: number, left = lines): number {
    return Math.max(0, Math.min(left, lines - FIRST));
}

export function fewerLeft(left: number): number {
    return Math.max(0, left - STEP);
}
