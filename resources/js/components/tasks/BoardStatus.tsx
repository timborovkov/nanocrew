import { useEffect, useEffectEvent, useState } from 'react';

import { Button } from '@/components/ui/button';
import { reveal } from '@/lib/reveal';
import { STATUSES } from '@/lib/tasks';
import type { TaskCard, TaskStatus } from '@/lib/tasks';

/** What someone just did to a task. */
export interface Done {
    before: string;
    title: string;
    after: string;
    /** The column it went to, which this names at the end. */
    to?: TaskStatus;
    /** What they can do about it. */
    offer?: Offer;
}

export type Offer =
    | { kind: 'restore'; id: number }
    | { kind: 'back'; task: TaskCard; from: TaskStatus; to: TaskStatus }
    | { kind: 'all' }
    | { kind: 'more' };

const LABELS: Record<Offer['kind'], string> = {
    restore: 'Undo',
    back: 'Undo',
    all: 'Show all',
    more: 'Show more',
};

/** How long it stays. After that, a deleted task is still among the deleted ones. */
const STAYS = 10_000;

interface Props {
    done: Done | undefined;
    onTake: (offer: Offer) => void;
    onColumn: (status: TaskStatus) => void;
    onHide: () => void;
}

/** Says what happened. It only shows with something to do about it, because the rest can be seen. */
export default function BoardStatus({ done, onTake, onColumn, onHide }: Props) {
    const [isWaiting, setWaiting] = useState(false);
    const hide = useEffectEvent(onHide);
    const offer = done?.offer;
    const to = done?.to;

    useEffect(() => {
        if (!done?.offer || isWaiting) {
            return undefined;
        }

        const timer = setTimeout(hide, STAYS);

        return () => clearTimeout(timer);
    }, [done, isWaiting]);

    return (
        <div
            role="status"
            // Nobody loses it while they reach for it...
            onPointerEnter={() => setWaiting(true)}
            onPointerLeave={() => setWaiting(false)}
            onFocus={() => setWaiting(true)}
            onBlur={() => setWaiting(false)}
            className={
                offer
                    ? 'fixed bottom-4 left-1/2 z-40 flex w-max max-w-[calc(100%-2rem)] -translate-x-1/2 items-center rounded-lg bg-foreground py-1.5 pr-1.5 pl-3.5 text-body whitespace-pre text-background shadow-lg'
                    : 'sr-only'
            }
        >
            {done && (
                <>
                    <span className="shrink-0">{done.before}</span>
                    <bdi className="min-w-8 truncate">{reveal(done.title)}</bdi>
                    <span className="shrink-0">{done.after}</span>
                </>
            )}
            {to && (
                <button
                    type="button"
                    className="shrink-0 rounded-sm font-medium underline underline-offset-3 outline-none focus-visible:ring-2 focus-visible:ring-background/60 pointer-coarse:min-h-10"
                    onClick={() => onColumn(to)}
                >
                    {STATUSES[to]}
                </button>
            )}
            {offer && (
                <Button
                    variant="ghost"
                    size="sm"
                    className="ml-3 hover:bg-background/15 hover:text-background"
                    onClick={() => {
                        // It's gone from under the pointer without another word...
                        setWaiting(false);
                        onTake(offer);
                    }}
                >
                    {LABELS[offer.kind]}
                </Button>
            )}
        </div>
    );
}
