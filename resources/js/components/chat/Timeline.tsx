import { ArrowDownIcon } from 'lucide-react';
import { useEffect, useRef, useState } from 'react';
import type { ReactNode, RefObject } from 'react';

import { Button } from '@/components/ui/button';
import { cn } from '@/lib/utils';

/** How many pixels may be left to scroll while someone still counts as reading the latest. */
const NEAR = 120;

interface Props {
    scroller: RefObject<HTMLDivElement | null>;
    children: ReactNode;
}

/** The scrolling part of a chat. It follows new messages, unless someone scrolled up to read. */
export default function Timeline({ scroller, children }: Props) {
    const content = useRef<HTMLDivElement>(null);
    const [atEnd, setAtEnd] = useState(true);

    useEffect(() => {
        const box = scroller.current;

        if (!box || !content.current) {
            return undefined;
        }

        let follows = true;
        let isUnfolding = false;
        let top = 0;

        const left = () => box.scrollHeight - box.scrollTop - box.clientHeight;

        // The smallest scroll up lets go, or a reply that's being written would keep pulling back...
        const onScroll = () => {
            const wentUp = box.scrollTop < top && left() > 1;

            follows = !wentUp && (follows || left() < NEAR);
            top = box.scrollTop;
            setAtEnd(follows || left() < NEAR);
        };

        // What someone unfolds has to stay where they pressed it...
        const onClick = ({ target }: MouseEvent) => {
            if (!(target instanceof Element && target.closest('summary, [data-unfolds]'))) {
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

            setAtEnd(left() < NEAR);
        });

        box.addEventListener('scroll', onScroll, { passive: true });
        box.addEventListener('click', onClick);
        size.observe(content.current);
        size.observe(box);

        return () => {
            box.removeEventListener('scroll', onScroll);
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
                className="h-full overflow-y-auto overscroll-contain outline-none focus-visible:inset-ring-2 focus-visible:inset-ring-ring"
            >
                <div ref={content} className="chat-column pt-5 pb-3">
                    <div className="chat-log">{children}</div>
                </div>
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
