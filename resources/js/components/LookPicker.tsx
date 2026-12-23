import { useId } from 'react';

import Glyph from '@/components/Glyph';
import type { Color } from '@/lib/types';

interface Look {
    color: Color;
    glyph: number;
}

interface Props extends Look {
    onPick: (look: Partial<Look>) => void;
}

const COLORS: Color[] = ['orange', 'teal', 'blue', 'amber', 'pink', 'green'];
const GLYPHS = [1, 2, 3, 4, 5, 6, 7, 8, 9, 10, 11, 12];

const option =
    'relative flex cursor-pointer items-center justify-center rounded-lg border border-transparent p-1.5 hover:bg-accent pointer-coarse:py-2 has-checked:border-ring has-checked:bg-accent has-focus-visible:ring-3 has-focus-visible:ring-ring/50';

/** A colour and a face for a nano. */
export default function LookPicker({ color, glyph, onPick }: Props) {
    const name = useId();
    // One from before there was a choice can have a face that isn't among these...
    const glyphs = GLYPHS.includes(glyph) ? GLYPHS : [glyph, ...GLYPHS.slice(0, -1)];

    return (
        <div className="space-y-3">
            <fieldset>
                <legend className="mb-1.5 text-label text-muted-foreground">Colour</legend>
                <div className="grid grid-cols-6 gap-1">
                    {COLORS.map((choice) => (
                        <label key={choice} className={option}>
                            <input
                                type="radio"
                                name={`${name}-color`}
                                aria-label={choice}
                                className="sr-only"
                                checked={choice === color}
                                onChange={() => onPick({ color: choice })}
                            />
                            <Glyph seed={glyph} color={choice} className="size-6" />
                        </label>
                    ))}
                </div>
            </fieldset>
            <fieldset>
                <legend className="mb-1.5 text-label text-muted-foreground">Face</legend>
                <div className="grid grid-cols-6 gap-1">
                    {glyphs.map((choice, index) => (
                        <label key={choice} className={option}>
                            <input
                                type="radio"
                                name={`${name}-glyph`}
                                aria-label={`Face ${index + 1}`}
                                className="sr-only"
                                checked={choice === glyph}
                                onChange={() => onPick({ glyph: choice })}
                            />
                            <Glyph seed={choice} color={color} className="size-6" />
                        </label>
                    ))}
                </div>
            </fieldset>
        </div>
    );
}
