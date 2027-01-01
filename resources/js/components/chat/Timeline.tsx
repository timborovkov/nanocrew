import { ArrowDownIcon } from 'lucide-react';
import { useEffect, useLayoutEffect, useRef, useState } from 'react';
import type { ReactNode, RefObject } from 'react';

import { Button } from '@/components/ui/button';
import { GROWS_ABOVE, LEAVE } from '@/lib/jump';
import { cn } from '@/lib/utils';

/** How many pixels may be left to scroll while someone still counts as reading the latest. */
const NEAR = 120;

/** How long after a chat opened or got older lines the browser may still move it by itself. */
const SETTLE = 500;

/** What someone scrolls with. */
const TOUCHES = ['touchstart', 'wheel', 'mousedown', 'keydown'];

interface Props {
    scroller: RefObject<HTMLDivElement | null>;
    /** Whether an earlier part is on its way. */
    loading?: boolean;
    /** Something to float above the chat. */
    notice?: ReactNode;
    /** Whether there's a face beside the messages, which needs its room. */
    faces?: boolean;
    /** Whether the chat begins right now, so even its first message moves into its place. */
    starting?: boolean;
    children: ReactNode;
}

/** The scrolling part of a chat. It follows new messages, unless someone scrolled up to read. */
export default function Timeline({
    scroller,
    loading,
    notice,
    faces,
    starting = false,
    children,
}: Props) {
    const content = useRef<HTMLDivElement>(null);
    const [atEnd, setAtEnd] = useState(true);
    const [live, setLive] = useState(starting);

    useEffect(() => {
        // What's there from the start stands still. Only what comes after it moves...
        const frame = requestAnimationFrame(() => setLive(true));

        return () => cancelAnimationFrame(frame);
    }, []);

    // Before the page is painted, or a chat that opens could show its top for a moment...
    useLayoutEffect(() => {
        const box = scroller.current;

        if (!box || !content.current) {
            return undefined;
        }

        let follows = true;
        let isLeaving = false;
        let isUnfolding = false;
        let wasTouched = false;
        let settled = performance.now() + SETTLE;
        let last = { top: 0, height: 0, room: 0 };

        const left = () => box.scrollHeight - box.scrollTop - box.clientHeight;
        const look = () => {
            last = { top: box.scrollTop, height: box.scrollHeight, room: box.clientHeight };
        };

        // The smallest scroll up lets go, or a reply that's being written would keep pulling back. A chat
        // that gets shorter, or gets more room, also moves up, but nobody did that...
        const onScroll = () => {
            const isResized = box.scrollHeight !== last.height || box.clientHeight !== last.room;
            const wentUp = !isResized && box.scrollTop < last.top && left() > 1;

            // An iPhone may put a chat back to where it was before older lines came above it...
            if (wentUp && follows && !wasTouched && performance.now() < settled) {
                box.scrollTop = box.scrollHeight;
                look();

                return;
            }

            // The first steps of a jump are still near the end...
            isLeaving = isLeaving && !wentUp && left() < NEAR;
            follows = !wentUp && (follows || (!isLeaving && left() < NEAR));
            look();
            setAtEnd(follows || left() < NEAR);
        };

        const grow = () => {
            settled = performance.now() + SETTLE;
            onScroll();
        };

        const touch = () => {
            wasTouched = true;
        };

        const leave = () => {
            follows = false;
            isLeaving = true;
            look();
        };

        // What someone unfolds has to stay where they pressed it...
        const onClick = ({ target }: MouseEvent) => {
            if (!(
                target instanceof Element &&
                target.closest('summary, .chat-tool button, [data-unfolds]')
            )) {
                return;
            }

            isUnfolding = true;
            // By the second frame it has its new height. If nothing grew, the next thing isn't it...
            requestAnimationFrame(() =>
                requestAnimationFrame(() => {
                    isUnfolding = false;
                }),
            );
        };

        const size = new ResizeObserver(() => {
            if (isUnfolding) {
                isUnfolding = false;
                follows = left() < NEAR;
            } else if (follows) {
                box.scrollTop = box.scrollHeight;
            }

            look();
            setAtEnd(left() < NEAR);
        });

        box.addEventListener('scroll', onScroll, { passive: true });
        box.addEventListener(LEAVE, leave);
        box.addEventListener(GROWS_ABOVE, grow);
        TOUCHES.forEach((type) => box.addEventListener(type, touch, { passive: true }));
        box.addEventListener('click', onClick);
        size.observe(content.current);
        size.observe(box);

        return () => {
            box.removeEventListener('scroll', onScroll);
            box.removeEventListener(LEAVE, leave);
            box.removeEventListener(GROWS_ABOVE, grow);
            TOUCHES.forEach((type) => box.removeEventListener(type, touch));
            box.removeEventListener('click', onClick);
            size.disconnect();
        };
    }, [scroller]);

    return (
        <div className="relative min-h-0 flex-1">
            <div
                ref={scroller}
                // Takes the focus from the button below, which goes away...
                tabIndex={-1}
                data-scroller
                className="@container/timeline isolate h-full overflow-y-auto overscroll-contain outline-none focus-visible:inset-ring-2 focus-visible:inset-ring-ring"
            >
                {/* With a mouse, the last message has its buttons in the space below it... */}
                <div ref={content} className="chat-column pt-6 pb-8 pointer-fine:pb-14">
                    <div
                        data-faces={faces || undefined}
                        data-live={live || undefined}
                        className="chat-log"
                    >
                        {children}
                    </div>
                </div>
            </div>
            {/* On top of it, because a mask would have it painted again with every step it scrolls... */}
            <div className="pointer-events-none absolute inset-x-0 top-0 h-4 bg-linear-to-b from-background" />
            <div className="pointer-events-none absolute inset-x-0 bottom-0 h-4 bg-linear-to-t from-background" />
            <div className="pointer-events-none absolute inset-x-0 top-2 flex flex-col items-center gap-2">
                <p
                    role="status"
                    className={cn(
                        loading &&
                            'rounded-full border bg-popover px-3 py-1 text-label text-muted-foreground',
                    )}
                >
                    {loading && 'Loading earlier messages'}
                </p>
                {notice}
            </div>
            <Button
                variant="outline"
                size="icon"
                aria-label="Jump to latest"
                inert={atEnd}
                onClick={() => {
                    scroller.current?.scrollTo({ top: scroller.current.scrollHeight });
                    scroller.current?.focus({ preventScroll: true });
                }}
                className={cn(
                    'absolute bottom-2 left-1/2 -translate-x-1/2 rounded-full transition-opacity dark:bg-popover dark:hover:bg-muted',
                    atEnd && 'opacity-0',
                )}
            >
                <ArrowDownIcon />
            </Button>
        </div>
    );
}
