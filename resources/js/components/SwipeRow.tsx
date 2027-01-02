import { useEffect, useEffectEvent, useRef, useState } from 'react';
import type { PointerEvent, ReactNode } from 'react';

import { swallowClick } from '@/lib/drag';
import { staysOpen } from '@/lib/screens';
import { followSwipe } from '@/lib/swipe';
import { cn } from '@/lib/utils';

interface Props {
    /** Buttons that show once a finger has pulled the row to the left. */
    actions: (close: () => void) => ReactNode;
    children: ReactNode;
}

/** A row with something behind it. Whoever can't pull it needs the same somewhere else. */
export default function SwipeRow({ actions, children }: Props) {
    const row = useRef<HTMLDivElement>(null);
    const behind = useRef<HTMLDivElement>(null);
    /** Whether anything behind it is in sight. Until then it isn't even there. */
    const [isShown, setShown] = useState(false);
    const [isOpen, setOpen] = useState(false);
    const [isHeld, setHeld] = useState(false);
    const width = () => behind.current?.offsetWidth ?? 0;

    const settle = useEffectEvent(() => {
        if (row.current && !isHeld) {
            row.current.style.translate = isOpen ? `${-width()}px` : '';
        }
    });

    useEffect(() => {
        settle();

        if (isHeld || isOpen) {
            return undefined;
        }

        // The buttons stay until the row covers them again...
        const timer = setTimeout(() => setShown(false), 300);

        return () => clearTimeout(timer);
    }, [isHeld, isOpen]);

    // Whatever else someone presses, they're done with this one...
    useEffect(() => {
        if (!isOpen) {
            return undefined;
        }

        const close = ({ target }: Event) => {
            if (behind.current?.contains(target as Node)) {
                return;
            }

            // It only puts the row back, and opens nothing...
            swallowClick();

            if (!row.current?.contains(target as Node)) {
                setOpen(false);
            }
        };

        window.addEventListener('pointerdown', close, { capture: true });

        return () => window.removeEventListener('pointerdown', close, { capture: true });
    }, [isOpen]);

    function pull(event: PointerEvent) {
        if (event.pointerType !== 'touch' || !event.isPrimary) {
            return;
        }

        const letGo = (opens: boolean) => {
            setHeld(false);
            setOpen(opens);
        };

        followSwipe(
            event.nativeEvent,
            { toward: 'left', from: isOpen ? width() : 0, bothWays: isOpen },
            {
                onStart: () => {
                    setShown(true);
                    setHeld(true);
                },
                onMove: (pulled) => {
                    // Past the buttons it gets heavy...
                    const free = Math.min(pulled, width());

                    if (row.current) {
                        row.current.style.translate = `${-(free + (pulled - free) / 4)}px`;
                    }
                },
                onEnd: (pulled, speed) => letGo(staysOpen(pulled, width(), speed)),
                onCancel: () => letGo(false),
                onTap: () => setOpen(false),
            },
        );
    }

    return (
        <div className={cn('group/row relative', isShown && 'overflow-hidden')}>
            {isShown && (
                <div ref={behind} className="absolute inset-y-0 right-0 flex">
                    {actions(() => setOpen(false))}
                </div>
            )}
            <div
                ref={row}
                className={cn('swipe-row relative', isShown && 'bg-background md:bg-sidebar')}
                data-held={isHeld || undefined}
                onPointerDown={pull}
            >
                {children}
            </div>
        </div>
    );
}
