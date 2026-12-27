import { useEffect, useState } from 'react';
import type { RefObject } from 'react';
import { flushSync } from 'react-dom';

import { GROWS_ABOVE } from '@/lib/jump';
import { whenQuiet } from '@/lib/typing';

/** About two screens of them. */
const FIRST = 30;

/** Few enough that a key pressed just then hardly waits, and enough to be done soon. */
const STEP = 10;

/** How long someone has to stop typing before more is drawn. */
const PAUSE = 500;

/** A page that's always at something, such as a reply, still gets on with it after this long. */
const LONGEST_WAIT = 200;

interface Gradual<Line> {
    shown: Line[];
    /** Draws what's left at once, for someone who goes to a line that isn't there yet. */
    drawAll: () => void;
}

/**
 * The lines of a chat, only the latest at first. The rest follows right after, out of sight, so a long
 * chat opens as fast as a short one. It waits while someone types.
 *
 * It's a few lines at a time, each time for good. As one piece of work that React may put off, it would
 * begin anew with every key and every word of a reply, and never be done while one is being written.
 */
export function useGradually<Line>(
    lines: Line[],
    scroller: RefObject<HTMLElement | null>,
): Gradual<Line> {
    const [left, setLeft] = useState(() => leftOf(lines.length));

    useEffect(() => {
        if (left === 0) {
            return undefined;
        }

        let cancel = whenQuiet(() => {
            cancel = whenIdle(() =>
                keepPlace(scroller.current, () => flushSync(() => setLeft(fewerLeft))),
            );
        }, PAUSE);

        return () => cancel();
    }, [left, scroller]);

    return {
        shown: left > 0 ? lines.slice(leftOf(lines.length, left)) : lines,
        drawAll: () => keepPlace(scroller.current, () => flushSync(() => setLeft(0))),
    };
}

/**
 * Draws something above what someone reads, and keeps that in its place. Browsers can do it too, but not all of
 * them, and only later, when the timeline can't tell it from someone scrolling any more.
 */
export function keepPlace(box: HTMLElement | null, draw: () => void): void {
    if (!box) {
        draw();

        return;
    }

    box.dispatchEvent(new Event(GROWS_ABOVE));

    const below = box.scrollHeight - box.scrollTop;

    box.style.overflowAnchor = 'none';
    draw();
    box.scrollTop = box.scrollHeight - below;
    box.style.overflowAnchor = '';
    box.dispatchEvent(new Event(GROWS_ABOVE));
}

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
