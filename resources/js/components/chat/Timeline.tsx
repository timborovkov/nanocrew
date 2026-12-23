import { ArrowDownIcon } from 'lucide-react';
import { useEffect, useRef, useState } from 'react';
import type { ReactNode, RefObject } from 'react';

import { Button } from '@/components/ui/button';
import { LEAVE } from '@/lib/jump';
import { cn } from '@/lib/utils';

/** How many pixels may be left to scroll while someone still counts as reading the latest. */
const NEAR = 120;

interface Props {
    scroller: RefObject<HTMLDivElement | null>;
    /** Whether an earlier part is on its way. */
    loading: boolean;
    /** Something to float above the chat. */
    notice?: ReactNode;
    children: ReactNode;
}

/** The scrolling part of a chat. It follows new messages, unless someone scrolled up to read. */
export default function Timeline({ scroller, loading, notice, children }: Props) {
    const content = useRef<HTMLDivElement>(null);
    const [atEnd, setAtEnd] = useState(true);

    useEffect(() => {
        const box = scroller.current;

        if (!box || !content.current) {
            return undefined;
        }

        let follows = true;
        let top = 0;

        const left = () => box.scrollHeight - box.scrollTop - box.clientHeight;

        // The smallest scroll up lets go, or a reply that's being written would keep pulling back...
        const onScroll = () => {
            const wentUp = box.scrollTop < top && left() > 1;

            follows = !wentUp && (follows || left() < NEAR);
            top = box.scrollTop;
            setAtEnd(follows || left() < NEAR);
        };

        const leave = () => {
            follows = false;
        };

        const size = new ResizeObserver(() => {
            if (follows) {
                box.scrollTop = box.scrollHeight;
            }

            setAtEnd(left() < NEAR);
        });

        box.addEventListener('scroll', onScroll, { passive: true });
        box.addEventListener(LEAVE, leave);
        size.observe(content.current);
        size.observe(box);

        return () => {
            box.removeEventListener('scroll', onScroll);
            box.removeEventListener(LEAVE, leave);
            size.disconnect();
        };
    }, [scroller]);

    return (
        <div className="relative min-h-0 flex-1">
            <div
                ref={scroller}
                data-scroller=""
                className="h-full overflow-y-auto overscroll-contain"
            >
                <div ref={content} className="chat-column pt-5 pb-3">
                    <div className="chat-log">{children}</div>
                </div>
            </div>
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
                onClick={() => scroller.current?.scrollTo({ top: scroller.current.scrollHeight })}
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
