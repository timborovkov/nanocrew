import { useId, useState } from 'react';
import type { KeyboardEvent, PointerEvent } from 'react';

import { Input } from '@/components/ui/input';
import { colorAt, COLORS, placeOf, readColor } from '@/lib/colors';

interface Props {
    color: string;
    onPick: (color: string) => void;
    /** Called while someone drags, before they've settled on one. */
    onTry: (color: string | undefined) => void;
}

/** How far an arrow key goes. */
const STEP = 0.025;

/** Any colour: a few to start from, a field of all hues, and its code for whoever knows it. */
export default function ColorField({ color, onPick, onTry }: Props) {
    const name = useId();

    return (
        <fieldset className="space-y-2.5">
            <legend className="mb-1.5 text-label text-muted-foreground">Colour</legend>
            <div className="grid grid-cols-10 gap-1">
                {COLORS.map((choice) => (
                    <label
                        key={choice.value}
                        className="relative aspect-square cursor-pointer rounded-full border-2 border-popover ring-ring transition-transform hover:scale-110 has-checked:ring-2 has-focus-visible:ring-3"
                        style={{ background: choice.value }}
                    >
                        <input
                            type="radio"
                            name={name}
                            aria-label={choice.name}
                            className="sr-only"
                            checked={choice.value === color}
                            onChange={() => onPick(choice.value)}
                        />
                    </label>
                ))}
            </div>
            <Hues color={color} onPick={onPick} onTry={onTry} />
            <Code key={color} color={color} onPick={onPick} />
        </fieldset>
    );
}

/** Every hue from left to right, and from plain at the bottom to strong at the top. */
function Hues({ color, onPick, onTry }: Props) {
    const [held, setHeld] = useState<string>();
    const shown = held ?? color;
    const { hue, strength } = placeOf(shown);

    function follow(event: PointerEvent<HTMLDivElement>) {
        const area = event.currentTarget.getBoundingClientRect();
        const within = (part: number) => Math.min(1, Math.max(0, part));
        const next = colorAt(
            // The last hue is the first one again...
            Math.min(0.999, within((event.clientX - area.left) / area.width)),
            within(1 - (event.clientY - area.top) / area.height),
        );

        setHeld(next);
        onTry(next);
    }

    function letGo(settled?: string) {
        setHeld(undefined);
        onTry(undefined);

        if (settled) {
            onPick(settled);
        }
    }

    function move(event: KeyboardEvent) {
        const [across, up] =
            {
                ArrowLeft: [-STEP, 0],
                ArrowRight: [STEP, 0],
                ArrowUp: [0, STEP],
                ArrowDown: [0, -STEP],
            }[event.key] ?? [];

        if (across !== undefined && up !== undefined) {
            event.preventDefault();
            onPick(colorAt((hue + across + 1) % 1, Math.min(1, Math.max(STEP, strength + up))));
        }
    }

    return (
        <div
            role="slider"
            tabIndex={0}
            aria-label="Any colour"
            aria-description="The arrow keys change the hue, and how strong it is"
            aria-valuemin={0}
            aria-valuemax={359}
            aria-valuenow={Math.round(hue * 359)}
            aria-valuetext={shown}
            className="color-hues relative h-24 cursor-crosshair touch-none rounded-lg outline-none focus-visible:ring-3 focus-visible:ring-ring/50"
            onKeyDown={move}
            onPointerDown={(event) => {
                event.currentTarget.setPointerCapture(event.pointerId);
                follow(event);
            }}
            onPointerMove={(event) => held && follow(event)}
            onPointerUp={() => letGo(held)}
            onPointerCancel={() => letGo()}
        >
            <span
                className="pointer-events-none absolute size-5 -translate-1/2 rounded-full border-3 border-popover shadow-md"
                style={{
                    left: `${hue * 100}%`,
                    top: `${(1 - strength) * 100}%`,
                    background: shown,
                }}
            />
        </div>
    );
}

function Code({ color, onPick }: Pick<Props, 'color' | 'onPick'>) {
    const [text, setText] = useState(color);
    const read = readColor(text);

    function settle() {
        if (read && read !== color) {
            onPick(read);
        } else {
            setText(color);
        }
    }

    return (
        <Input
            aria-label="Colour code"
            aria-invalid={!read}
            value={text}
            maxLength={9}
            spellCheck={false}
            className="font-mono"
            onChange={({ target }) => setText(target.value)}
            onBlur={settle}
            onKeyDown={(event) => {
                if (event.key === 'Enter') {
                    event.preventDefault();
                    settle();
                }
            }}
        />
    );
}
