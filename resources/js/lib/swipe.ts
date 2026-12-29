import { swallowClick } from '@/lib/drag';

/** How far a finger goes before it's clear which way. */
const SLOP = 10;
/** How much more it has to go that way than across it, or it scrolls. */
const LEAN = 1.2;
/** What counts for how fast it is in the end, in milliseconds. */
const RECENT = 80;

const WAYS = {
    right: (x: number, y: number) => [x, y] as const,
    left: (x: number, y: number) => [-x, y] as const,
    down: (x: number, y: number) => [y, x] as const,
};

interface Follower {
    onStart: () => void;
    /** Never less than nothing. */
    onMove: (pulled: number) => void;
    /** With its speed in pixels for each millisecond. That's below zero for a finger on its way back. */
    onEnd: (pulled: number, speed: number) => void;
    /** The browser took over. */
    onCancel?: () => void;
    /** It let go without pulling. */
    onTap?: () => void;
}

interface Options {
    toward: keyof typeof WAYS;
    /** How far it was pulled before. */
    from?: number;
    /** Whether it can also start by going back. */
    bothWays?: boolean;
}

/**
 * Follow a finger that may pull something away. What's under it needs a `touch-action` that leaves that
 * way to us, or the browser scrolls instead.
 */
export function followSwipe(
    down: PointerEvent,
    { toward, from = 0, bothWays = false }: Options,
    follower: Follower,
): () => void {
    const listening = new AbortController();
    const { signal } = listening;
    const way = WAYS[toward];
    let isPulling = false;
    let start = 0;
    let pulled = from;
    let seen: { at: number; pulled: number }[] = [];

    const cancel = () => {
        if (signal.aborted) {
            return;
        }

        listening.abort();

        if (isPulling) {
            follower.onCancel?.();
        }
    };

    const move = (event: PointerEvent) => {
        if (event.pointerId !== down.pointerId) {
            return;
        }

        const [along, across] = way(event.clientX - down.clientX, event.clientY - down.clientY);

        if (!isPulling) {
            if (Math.hypot(along, across) < SLOP) {
                return;
            }

            const length = bothWays ? Math.abs(along) : along;

            if (length < LEAN * Math.abs(across)) {
                listening.abort();

                return;
            }

            isPulling = true;
            // From here on, so it doesn't jump by what it took to be sure...
            start = along;
            swallowClick();
            follower.onStart();
        }

        pulled = Math.max(0, from + along - start);
        seen = [
            ...seen.filter(({ at }) => at > event.timeStamp - RECENT),
            { at: event.timeStamp, pulled },
        ];
        follower.onMove(pulled);
    };

    const up = (event: PointerEvent) => {
        if (event.pointerId !== down.pointerId) {
            return;
        }

        listening.abort();

        if (isPulling) {
            follower.onEnd(pulled, speedOf(seen, event.timeStamp));
        } else {
            follower.onTap?.();
        }
    };

    window.addEventListener('pointermove', move, { signal });
    window.addEventListener('pointerup', up, { signal });
    window.addEventListener(
        'pointercancel',
        (event) => event.pointerId === down.pointerId && cancel(),
        { signal },
    );
    window.addEventListener('blur', cancel, { signal });

    return cancel;
}

/** A finger that rested before it let go wasn't fast. */
function speedOf(seen: { at: number; pulled: number }[], now: number): number {
    const recent = seen.filter(({ at }) => at > now - RECENT);
    const [first] = recent;
    const last = recent.at(-1);

    return first && last && last.at > first.at
        ? (last.pulled - first.pulled) / (last.at - first.at)
        : 0;
}
