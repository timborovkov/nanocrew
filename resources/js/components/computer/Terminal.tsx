import { useEffect, useEffectEvent, useRef } from 'react';

import { openTerminal } from '@/lib/terminal';
import type { TerminalOptions } from '@/lib/terminal';
import { cn } from '@/lib/utils';

interface Props extends TerminalOptions {
    label: string;
    className?: string;
}

/** A new terminal. It connects when it's put on the page, and ends when it's taken off. */
export default function Terminal({
    path,
    onOpen,
    onAway,
    onEnd,
    onAddress,
    onLeave,
    onControlUsed,
    label,
    className,
}: Props) {
    const target = useRef<HTMLDivElement>(null);
    const opened = useEffectEvent(onOpen);
    const away = useEffectEvent(onAway);
    const ended = useEffectEvent(onEnd);
    const picked = useEffectEvent(onAddress);
    const leaving = useEffectEvent(onLeave);
    const controlUsed = useEffectEvent(onControlUsed);

    useEffect(() => {
        if (!target.current) {
            return undefined;
        }

        return openTerminal(target.current, {
            path,
            onOpen: (terminal) => opened(terminal),
            onAway: (isAway) => away(isAway),
            onEnd: (reason) => ended(reason),
            onAddress: (address) => picked(address),
            onLeave: () => leaving(),
            onControlUsed: () => controlUsed(),
        });
    }, [path]);

    return (
        <div
            ref={target}
            role="group"
            aria-label={label}
            className={cn('touch-none overflow-hidden font-mono text-label', className)}
        />
    );
}
