import { useEffect, useRef, useState } from 'react';
import type { PointerEvent } from 'react';

import { followPointer } from '@/lib/drag';
import type { TaskCard, TaskStatus } from '@/lib/tasks';

/** A card in someone's hand, as it was when they took it. */
export interface Held {
    task: TaskCard;
    width: number;
    height: number;
    /** The column it's over. */
    over: TaskStatus | undefined;
    /** Whether that's only its name, so there's no place to show in it. */
    isFolded: boolean;
}

/** This close to the side of the board, it scrolls by itself. */
const EDGE = 48;
const STEP = 10;

const MARGIN = 8;
const BELOW = 28;

/** Lets people drag cards onto anything in the board that has a `data-column`. */
export function useCardDrag(onDrop: (task: TaskCard, status: TaskStatus) => void) {
    const [held, setHeld] = useState<Held>();
    const board = useRef<HTMLDivElement>(null);
    const hand = useRef<HTMLDivElement>(null);
    const letGo = useRef<() => void>(undefined);
    // The board can change while the card is in the hand, so what counts is how it is on the drop...
    const drop = useRef(onDrop);

    useEffect(() => {
        drop.current = onDrop;
    }, [onDrop]);

    useEffect(() => {
        const element = board.current;
        const stay = (event: TouchEvent) => letGo.current && event.preventDefault();

        // A browser only asks before it scrolls if this was there when the finger came down...
        element?.addEventListener('touchmove', stay, { passive: false });

        return () => {
            element?.removeEventListener('touchmove', stay);
            letGo.current?.();
        };
    }, []);

    function grab(event: PointerEvent<HTMLElement>, task: TaskCard) {
        if (event.button !== 0 || !event.isPrimary) {
            return;
        }

        const card = event.currentTarget;
        const { left, top, width, height } = card.getBoundingClientRect();
        const [dx, dy] = [event.clientX - left, event.clientY - top];
        let at = { x: event.clientX, y: event.clientY };
        let over: TaskStatus | undefined;
        let frame: number | undefined;
        let scrolling: ReturnType<typeof setInterval> | undefined;

        const look = () => {
            const target = columnAt(at.x, at.y);
            const isFolded = target instanceof HTMLButtonElement;

            if (hand.current) {
                // Whole on the screen, and below a name it would hide...
                const x = Math.max(MARGIN, Math.min(at.x - dx, innerWidth - width - MARGIN));
                const y = isFolded ? at.y + BELOW : at.y - dy;
                hand.current.style.transform = `translate3d(${x}px, ${y}px, 0)`;
            }

            // Between two columns it's still over the last one...
            if (!target && isInside(board.current, at)) {
                return;
            }

            over = target?.dataset.column as TaskStatus | undefined;
            setHeld((now) =>
                now && (now.over !== over || now.isFolded !== isFolded)
                    ? { ...now, over, isFolded }
                    : now,
            );
        };
        // A pointer says more often where it is than anything is drawn...
        const lookSoon = () => {
            if (frame === undefined) {
                frame = requestAnimationFrame(() => {
                    frame = undefined;
                    look();
                });
            }
        };
        const stop = followPointer(event.nativeEvent, card, {
            onStart: () => {
                letGo.current = stop;
                setHeld({ task, width, height, over: undefined, isFolded: false });
                scrolling = setInterval(() => {
                    if (scrollAtEdge(board.current, at.x)) {
                        look();
                    }
                }, 16);
            },
            onMove: (x, y) => {
                at = { x, y };
                lookSoon();
            },
            onEnd: (isDropped) => {
                clearInterval(scrolling);

                if (frame !== undefined) {
                    cancelAnimationFrame(frame);
                    look();
                }

                letGo.current = undefined;
                setHeld(undefined);

                if (isDropped && over) {
                    drop.current(task, over);
                }
            },
        });
    }

    return { held, board, hand, grab };
}

function columnAt(x: number, y: number): HTMLElement | null | undefined {
    return document.elementFromPoint(x, y)?.closest<HTMLElement>('[data-column]');
}

function isInside(element: Element | null, { x, y }: { x: number; y: number }): boolean {
    const box = element?.getBoundingClientRect();

    return !!box && x >= box.left && x <= box.right && y >= box.top && y <= box.bottom;
}

function scrollAtEdge(element: Element | null, x: number): boolean {
    if (!element) {
        return false;
    }

    const { left, right } = element.getBoundingClientRect();
    const before = element.scrollLeft;

    if (x > right - EDGE) {
        element.scrollLeft += STEP;
    } else if (x < left + EDGE) {
        element.scrollLeft -= STEP;
    }

    return element.scrollLeft !== before;
}
