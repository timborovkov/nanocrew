import { useState } from 'react';
import type { MouseEvent } from 'react';

import { asImage } from '@/lib/artifacts';
import type { Commenting } from '@/lib/comments';
import { reveal } from '@/lib/reveal';
import { cn } from '@/lib/utils';

interface Props {
    source: string;
    title: string;
    canShow: boolean;
    commenting?: Commenting;
}

export default function DrawingImage({ source, title, canShow, commenting }: Props) {
    /** How wide it is for its height, once the browser knows. */
    const [ratio, setRatio] = useState<number>();

    if (!canShow) {
        return (
            <p className="my-auto py-10 text-center text-body text-muted-foreground">
                This drawing is too complicated to show.
            </p>
        );
    }

    return (
        // Most drawings are made for paper, and black lines are gone on a dark page...
        <div data-theme="light" className="my-auto rounded-xl bg-background p-5 md:p-8 print:p-0">
            <div
                className="relative mx-auto print:w-auto!"
                // Just as big as the drawing, so a point of one is a point of the other...
                style={ratio ? { width: `min(100%, ${70 * ratio}dvh)` } : undefined}
            >
                <img
                    src={asImage(source)}
                    alt={reveal(title)}
                    className={cn(
                        'w-full object-contain print:max-h-none',
                        !ratio && 'max-h-[70dvh]',
                    )}
                    onLoad={({ currentTarget: { naturalWidth: width, naturalHeight: height } }) =>
                        setRatio(width && height ? width / height : undefined)
                    }
                />
                {commenting && ratio && <Points commenting={commenting} />}
            </div>
        </div>
    );
}

/** Where there are comments on a drawing. A press anywhere else starts one there. */
function Points({ commenting: { marks, active, onPick, onOpen } }: { commenting: Commenting }) {
    const isKnown = marks.some(({ spot }) => spot === active);

    function pick({ currentTarget, clientX, clientY, detail }: MouseEvent<HTMLButtonElement>) {
        const { left, top, width, height } = currentTarget.getBoundingClientRect();

        // With the keyboard there's no point, so it's about all of it...
        onPick?.(
            detail === 0
                ? undefined
                : {
                      kind: 'point',
                      x: Math.round(((clientX - left) / width) * 100),
                      y: Math.round(((clientY - top) / height) * 100),
                  },
        );
    }

    return (
        <div className="absolute inset-0 print:hidden">
            {onPick && (
                <button
                    type="button"
                    aria-label="Comment on this drawing"
                    title="Comment here"
                    className="absolute inset-0 cursor-crosshair rounded-md outline-none focus-visible:ring-3 focus-visible:ring-ring/50"
                    onClick={pick}
                />
            )}
            {marks.map(
                ({ id, spot }, index) =>
                    spot.kind === 'point' && (
                        <button
                            key={id}
                            type="button"
                            aria-label={`Show comment ${index + 1}`}
                            className={cn(
                                PIN,
                                'text-label tabular-nums after:absolute after:-inset-2 after:content-[""]',
                                spot === active && 'ring-3 ring-ring/50',
                            )}
                            style={{ left: `${spot.x}%`, top: `${spot.y}%` }}
                            onClick={() => onOpen(id)}
                        >
                            {index + 1}
                        </button>
                    ),
            )}
            {active?.kind === 'point' && !isKnown && (
                <span
                    aria-hidden="true"
                    className={cn(PIN, 'ring-3 ring-ring/50')}
                    style={{ left: `${active.x}%`, top: `${active.y}%` }}
                />
            )}
        </div>
    );
}

const PIN =
    'absolute flex size-6 -translate-x-1/2 -translate-y-1/2 items-center justify-center rounded-full bg-primary font-medium text-primary-foreground shadow-md outline-none focus-visible:ring-3 focus-visible:ring-ring/50';
