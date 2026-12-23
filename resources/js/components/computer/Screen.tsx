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
    control,
    exposed,
    onOpen,
    onEnd,
    label,
    className,
}: Props) {
    const target = useRef<HTMLDivElement>(null);
    const opened = useEffectEvent(onOpen);
    const ended = useEffectEvent(onEnd);

    useEffect(() => {
        if (!target.current) {
            return undefined;
        }

        return openScreen(target.current, {
            nanoId,
            control,
            exposed,
            onOpen: (screen) => opened(screen),
            onEnd: (ending) => ended(ending),
        });
    }, [nanoId, control, exposed]);

    return (
        <div ref={target} role="group" aria-label={label} className={cn('size-full', className)} />
    );
}
