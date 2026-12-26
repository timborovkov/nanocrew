/** As much of an element as decides whether a finger scrolls it. */
export interface Part {
    scrollTop: number;
    scrollLeft: number;
    scrollHeight: number;
    scrollWidth: number;
    clientHeight: number;
    clientWidth: number;
}

const SCROLLS = /auto|scroll/;

/** Whether something between a touch and the page still has room to go the way the finger does. */
export function hasRoom(
    parts: { part: Part; overflowX: string; overflowY: string }[],
    x: number,
    y: number,
): boolean {
    const isSideways = Math.abs(x) > Math.abs(y);

    return parts.some(({ part, overflowX, overflowY }) => {
        if (!SCROLLS.test(isSideways ? overflowX : overflowY)) {
            return false;
        }

        const [before, all, seen, moved] = isSideways
            ? [part.scrollLeft, part.scrollWidth, part.clientWidth, x]
            : [part.scrollTop, part.scrollHeight, part.clientHeight, y];

        // A finger that goes down brings back what's above...
        return moved > 0 ? before > 0 : before + seen < all - 1;
    });
}

/**
 * Keep a finger from moving the page itself, until what's returned is called. With its keyboard open,
 * an iPhone lets any drag that scrolls nothing else slide the whole page, whatever its styles say.
 */
export function holdStill(page: Document): () => void {
    let from: { x: number; y: number } | undefined;

    const start = ({ touches }: TouchEvent) => {
        const [touch] = touches;

        // Two fingers zoom...
        from = touch && touches.length === 1 ? { x: touch.clientX, y: touch.clientY } : undefined;
    };

    const move = (event: TouchEvent) => {
        const [touch] = event.touches;

        if (!from || !touch || event.touches.length > 1 || !event.cancelable) {
            return;
        }

        const target = event.target as Element;

        if (isAdjusting(page, target)) {
            return;
        }

        if (!hasRoom(partsOver(target), touch.clientX - from.x, touch.clientY - from.y)) {
            event.preventDefault();
        }
    };

    page.addEventListener('touchstart', start, { passive: true });
    page.addEventListener('touchmove', move, { passive: false });

    return () => {
        page.removeEventListener('touchstart', start);
        page.removeEventListener('touchmove', move);
    };
}

/** A slider, or the ends of what's selected, which move with the finger as well. */
function isAdjusting(page: Document, target: Element): boolean {
    if (target.matches('input[type=range]') || page.getSelection()?.isCollapsed === false) {
        return true;
    }

    const field = page.activeElement;

    return (
        (field instanceof HTMLTextAreaElement || field instanceof HTMLInputElement) &&
        field.selectionStart !== field.selectionEnd
    );
}

function partsOver(target: Element) {
    const parts = [];

    for (let part: Element | null = target; part; part = part.parentElement) {
        // The page itself is what has to stay...
        if (part !== document.body && part !== document.documentElement) {
            const { overflowX, overflowY } = getComputedStyle(part);

            parts.push({ part, overflowX, overflowY });
        }
    }

    return parts;
}
