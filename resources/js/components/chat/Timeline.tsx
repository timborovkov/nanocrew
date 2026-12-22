import { ArrowDownIcon } from 'lucide-react';
import { useEffect, useRef, useState } from 'react';
import type { ReactNode, RefObject } from 'react';

import { Button } from '@/components/ui/button';
import { cn } from '@/lib/utils';

/** How many pixels may be left to scroll while someone still counts as reading the latest. */
const NEAR = 120;

interface Props {
    scroller: RefObject<HTMLDivElement | null>;
    /** Whether an earlier part is on its way. */
    loading: boolean;
    children: ReactNode;
}

/** The scrolling part of a chat. It follows new messages, unless someone scrolled up to read. */
export default function Timeline({ scroller, loading, children }: Props) {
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

        const size = new ResizeObserver(() => {
            if (follows) {
                box.scrollTop = box.scrollHeight;
            }

            setAtEnd(left() < NEAR);
        });

        box.addEventListener('scroll', onScroll, { passive: true });
        size.observe(content.current);
        size.observe(box);

        return () => {
            box.removeEventListener('scroll', onScroll);
            size.disconnect();
        };
    }, [scroller]);

    return (
        <div className="relative min-h-0 flex-1">
            <div ref={scroller} className="h-full overflow-y-auto overscroll-contain">
                <div ref={content} className="chat-column pt-5 pb-3">
                    <div className="chat-log">{children}</div>
                </div>
            </div>
            <p
                role="status"
                className={cn(
                    'pointer-events-none absolute top-2 left-1/2 -translate-x-1/2 rounded-full border bg-popover px-3 py-1 text-label text-muted-foreground transition-opacity',
                    !loading && 'opacity-0',
                )}
            >
                {loading && 'Loading earlier messages'}
            </p>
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
