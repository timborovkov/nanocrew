import { useEffect, useEffectEvent, useRef } from 'react';

import { openScreen } from '@/lib/screen';
import type { ScreenOptions } from '@/lib/screen';
import { cn } from '@/lib/utils';

interface Props extends ScreenOptions {
    label: string;
    className?: string;
}

/** A nano's screen, as it is right now. It connects when it's put on the page. */
export default function Screen({
    nanoId,
    screen,
    subagentId,
    control,
    exposed,
    onOpen,
    onEnd,
    onPaste,
    label,
    className,
}: Props) {
    const target = useRef<HTMLDivElement>(null);
    const opened = useEffectEvent(onOpen);
    const ended = useEffectEvent(onEnd);
    const pasted = useEffectEvent((fits: boolean) => onPaste?.(fits));

    useEffect(() => {
        if (!target.current) {
            return undefined;
        }

        return openScreen(target.current, {
            nanoId,
            screen,
            subagentId,
            control,
            exposed,
            onOpen: (open) => opened(open),
            onEnd: (ending) => ended(ending),
            onPaste: (fits) => pasted(fits),
        });
    }, [nanoId, screen, subagentId, control, exposed]);

    return (
        <div ref={target} role="group" aria-label={label} className={cn('size-full', className)} />
    );
}
