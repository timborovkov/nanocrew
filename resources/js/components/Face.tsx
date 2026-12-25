import { useEffect, useState } from 'react';

import Character from '@/components/Character';
import { isCharacter } from '@/lib/characters';
import { tint } from '@/lib/colors';
import { cellsOf } from '@/lib/glyph';
import type { Look } from '@/lib/types';
import { cn } from '@/lib/utils';

interface Props {
    /** The nano's, or a look someone is still putting together. */
    nano: Look & { id?: number };
    /** The address of a picture that isn't saved yet, in place of the look's own. */
    photo?: string;
    className?: string;
    /** Whether the nano is at work. */
    busy?: boolean;
    /** Whether its pattern may play while it's busy. Once on a page is enough. */
    lively?: boolean;
}

/** A nano's face: its picture, or a pattern that's always the same for the same number. */
export default function Face({
    nano: { id, glyph, color, picture },
    photo,
    className = 'size-10',
    busy = false,
    lively = false,
}: Props) {
    const address = photo ?? (picture && id ? `/nanos/${id}/pictures/${picture}` : undefined);

    return (
        <span
            aria-hidden="true"
            style={tint(color)}
            data-busy={busy || undefined}
            className={cn('face', className)}
        >
            {!photo && isCharacter(picture) ? (
                <Character name={picture} />
            ) : address ? (
                <img src={address} alt="" draggable={false} className="size-full object-cover" />
            ) : (
                <Pattern seed={glyph} playing={busy && lively} />
            )}
        </span>
    );
}

/** How long each pattern stays while a nano thinks. */
const STEP = 110;

function Pattern({ seed, playing }: { seed: number; playing: boolean }) {
    const [step, setStep] = useState(0);

    useEffect(() => {
        if (!playing || matchMedia('(prefers-reduced-motion: reduce)').matches) {
            return undefined;
        }

        const timer = setInterval(() => setStep((step) => step + 1), STEP);

        return () => {
            clearInterval(timer);
            // It settles back on its own face...
            setStep(0);
        };
    }, [playing]);

    return (
        <svg viewBox="-1.25 -1.25 7.5 7.5" shapeRendering="crispEdges" className="size-full">
            {cellsOf(seed + step * 31).map(([x, y]) => (
                <rect key={`${x}-${y}`} x={x} y={y} width="1" height="1" className="face-deep" />
            ))}
        </svg>
    );
}
