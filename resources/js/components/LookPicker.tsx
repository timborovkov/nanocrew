import { ImageUpIcon } from 'lucide-react';
import { useId, useRef, useState } from 'react';

import ColorField from '@/components/ColorField';
import Face from '@/components/Face';
import Problem from '@/components/Problem';
import { Button } from '@/components/ui/button';
import { Popover, PopoverContent, PopoverTrigger } from '@/components/ui/popover';
import { CHARACTERS } from '@/lib/characters';
import type { Look } from '@/lib/types';

interface Props {
    /** With its ID, once there is one. */
    look: Look & { id?: number };
    /** The address of a picture that isn't saved yet. */
    photo?: string;
    problem?: string;
    onPick: (look: Partial<Look>) => void;
    onPhoto: (file: File) => void;
}

const GLYPHS = [1, 2, 3, 4, 5, 6, 7, 8, 9, 10, 11, 12];

/** A nano's face, which opens everything there is to change about it. */
export default function LookPicker({ look, photo, problem, onPick, onPhoto }: Props) {
    // While someone drags over the colours, only the faces here follow...
    const [tried, setTried] = useState<string>();
    const shown = { ...look, color: tried ?? look.color };

    return (
        <Popover>
            <PopoverTrigger
                aria-label="Change look"
                className="mx-auto block rounded-[28%] outline-none transition-transform hover:scale-105 focus-visible:ring-3 focus-visible:ring-ring/50 active:scale-95"
            >
                <Face nano={shown} photo={photo} className="size-24" />
            </PopoverTrigger>
            <PopoverContent className="max-h-(--available-height) w-80 gap-4 overflow-y-auto p-3">
                <Pictures look={shown} photo={photo} onPick={onPick} onPhoto={onPhoto} />
                <Problem text={problem} />
                <ColorField
                    color={look.color}
                    onPick={(color) => onPick({ color })}
                    onTry={setTried}
                />
            </PopoverContent>
        </Popover>
    );
}

const option =
    'relative cursor-pointer rounded-[28%] ring-ring transition-transform hover:scale-108 has-checked:ring-2 has-focus-visible:ring-3';

function Pictures({ look, photo, onPick, onPhoto }: Omit<Props, 'problem'>) {
    const name = useId();
    const input = useRef<HTMLInputElement>(null);
    // One from before there was a choice can have a pattern that isn't among these...
    const glyphs = GLYPHS.includes(look.glyph) ? GLYPHS : [look.glyph, ...GLYPHS.slice(0, -1)];
    const plain = { glyph: look.glyph, color: look.color };

    return (
        <fieldset className="space-y-2.5">
            <legend className="mb-1.5 text-label text-muted-foreground">Picture</legend>
            <Button variant="secondary" className="w-full" onClick={() => input.current?.click()}>
                <ImageUpIcon /> Upload a picture
            </Button>
            <input
                ref={input}
                hidden
                type="file"
                aria-label="A picture from your device"
                accept="image/png,image/jpeg,image/gif,image/webp"
                onChange={({ target }) => {
                    const [file] = target.files ?? [];
                    target.value = '';

                    if (file) {
                        onPhoto(file);
                    }
                }}
            />
            <div className="grid grid-cols-6 gap-2">
                {CHARACTERS.map((picture) => (
                    <label key={picture} className={option}>
                        <input
                            type="radio"
                            name={name}
                            aria-label={picture}
                            className="sr-only"
                            checked={!photo && picture === look.picture}
                            onChange={() => onPick({ picture })}
                        />
                        <Face nano={{ ...plain, picture }} className="size-full" />
                    </label>
                ))}
                {glyphs.map((glyph, index) => (
                    <label key={glyph} className={option}>
                        <input
                            type="radio"
                            name={name}
                            aria-label={`Pattern ${index + 1}`}
                            className="sr-only"
                            checked={!photo && !look.picture && glyph === look.glyph}
                            onChange={() => onPick({ glyph, picture: null })}
                        />
                        <Face
                            nano={{ glyph, color: look.color, picture: null }}
                            className="aspect-square size-full"
                        />
                    </label>
                ))}
            </div>
        </fieldset>
    );
}
