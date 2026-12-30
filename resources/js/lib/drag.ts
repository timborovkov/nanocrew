/** How long a finger rests on something before it picks it up. Moving sooner scrolls. */
const HOLD = 300;
/** How far a mouse goes before it drags, and how far a finger may slip while it rests. */
const SLOP = 6;

interface Follower {
    onStart: () => void;
    onMove: (x: number, y: number) => void;
    onEnd: (isDropped: boolean) => void;
}

/**
 * Follow a mouse or finger that went down on something people can drag, until it lets go. Escape
 * calls it off, and so does the function this returns.
 */
export function followPointer(
    down: PointerEvent,
    element: Element,
    follower: Follower,
    hold = HOLD,
): () => void {
    const isMouse = down.pointerType === 'mouse';
    const listening = new AbortController();
    const { signal } = listening;
    let isHeld = false;
    let [x, y] = [down.clientX, down.clientY];

    const pickUp = () => {
        isHeld = true;
        swallowClick();
        follower.onStart();
        follower.onMove(x, y);
    };
    const waiting = isMouse ? undefined : setTimeout(pickUp, hold);
    const end = (isDropped: boolean) => {
        if (signal.aborted) {
            return;
        }

        clearTimeout(waiting);
        listening.abort();

        if (isHeld) {
            follower.onEnd(isDropped);
        }
    };
    const isOurs = (event: PointerEvent) => event.pointerId === down.pointerId;

    // On the window, because someone else's change can take away the element itself...
    window.addEventListener(
        'pointermove',
        (event) => {
            if (!isOurs(event)) {
                return;
            }

            const isFar = Math.hypot(event.clientX - x, event.clientY - y) > SLOP;

            if (!isHeld && !isFar) {
                return;
            }

            if (!isHeld && !isMouse) {
                end(false);

                return;
            }

            [x, y] = [event.clientX, event.clientY];

            if (isHeld) {
                follower.onMove(x, y);
            } else {
                pickUp();
            }
        },
        { signal },
    );
    window.addEventListener('pointerup', (event) => isOurs(event) && end(true), { signal });
    window.addEventListener('pointercancel', (event) => isOurs(event) && end(false), { signal });
    window.addEventListener('blur', () => end(false), { signal });
    window.addEventListener(
        'keydown',
        (event) => {
            if (isHeld && event.key === 'Escape') {
                event.preventDefault();
                event.stopPropagation();
                end(false);
            }
        },
        { signal, capture: true },
    );
    // A long press would open the browser's own menu...
    window.addEventListener('contextmenu', (event) => !isMouse && event.preventDefault(), {
        signal,
    });
    // An element that's gone still gets the finger's events, and nothing around it does...
    element.addEventListener('touchmove', (event) => isHeld && event.preventDefault(), {
        signal,
        passive: false,
    });

    return () => end(false);
}

/** Letting go of what was dragged isn't a click on it. */
export function swallowClick(): void {
    const listening = new AbortController();
    const { signal } = listening;

    window.addEventListener(
        'click',
        (event) => {
            // The keyboard clicks too, and means it...
            if (event.detail > 0) {
                event.preventDefault();
                event.stopPropagation();
            }

            listening.abort();
        },
        { signal, capture: true },
    );
    // Once a finger lets go, browsers act out a mouse too, which would close what it just opened...
    window.addEventListener('mousedown', (event) => event.stopPropagation(), {
        signal,
        capture: true,
    });
    window.addEventListener('pointerdown', () => listening.abort(), { signal, capture: true });
}
