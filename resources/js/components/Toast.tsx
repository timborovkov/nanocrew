import { useEffect, useEffectEvent, useState } from 'react';
import type { ReactNode } from 'react';

import { Button } from '@/components/ui/button';
import { cn } from '@/lib/utils';

/** Long enough to read it and still change one's mind. */
const STAYS = 10_000;
/** Without anything to press. */
const BRIEF = 4_000;

interface Props {
    /** Another one takes the place of the last, and moves in anew. */
    id: string | number | undefined;
    children: ReactNode;
    /** What they can do about it. */
    offer?: { label: string; onTake: () => void };
    /** Only for a screen reader, where everyone else can see what happened. */
    quiet?: boolean;
    isProblem?: boolean;
    onHide: () => void;
}

/** Says what just happened, in a line above everything at the bottom, and goes away by itself. */
export default function Toast({ id, children, offer, quiet, isProblem, onHide }: Props) {
    const [isWaiting, setWaiting] = useState(false);
    const hide = useEffectEvent(onHide);
    const isShown = id !== undefined && !quiet;
    const stays = offer ? STAYS : BRIEF;

    useEffect(() => {
        if (!isShown || isWaiting) {
            return undefined;
        }

        const timer = setTimeout(hide, stays);

        return () => clearTimeout(timer);
    }, [id, isShown, isWaiting, stays]);

    return (
        <div
            role={isProblem ? 'alert' : 'status'}
            // Nobody loses it while they reach for it...
            onPointerEnter={() => setWaiting(true)}
            onPointerLeave={() => setWaiting(false)}
            onFocus={() => setWaiting(true)}
            onBlur={() => setWaiting(false)}
            className={isShown ? 'toast-place' : 'sr-only'}
        >
            {id !== undefined && (
                <div
                    key={id}
                    className={cn(
                        isShown &&
                            'toast flex min-h-10 items-center rounded-xl bg-foreground px-3.5 py-1 text-body whitespace-pre text-background shadow-lg',
                        offer && 'pr-1.5',
                    )}
                >
                    {children}
                    {offer && (
                        <Button
                            variant="ghost"
                            size="sm"
                            className="ml-3 hover:bg-background/15 hover:text-background"
                            onClick={() => {
                                // It's gone from under the pointer without another word...
                                setWaiting(false);
                                offer.onTake();
                            }}
                        >
                            {offer.label}
                        </Button>
                    )}
                </div>
            )}
        </div>
    );
}
