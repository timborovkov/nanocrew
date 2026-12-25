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

const ARROWS: Record<string, [across: number, up: number]> = {
    ArrowLeft: [-STEP, 0],
    ArrowRight: [STEP, 0],
    ArrowUp: [0, STEP],
    ArrowDown: [0, -STEP],
};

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
            <Code color={color} onPick={onPick} />
        </fieldset>
    );
}

/** Every hue from left to right, and from plain at the bottom to strong at the top. */
function Hues({ color, onPick, onTry }: Props) {
    // A grey has no hue, so where someone is stays here until they leave...
    const [aim, setAim] = useState<{ hue: number; strength: number }>();
    const { hue, strength } = aim ?? placeOf(color);
    const shown = aim ? colorAt(hue, strength) : color;

    function go(hue: number, strength: number) {
        setAim({ hue, strength });
        onTry(colorAt(hue, strength));
    }

    function follow(event: PointerEvent<HTMLDivElement>) {
        const area = event.currentTarget.getBoundingClientRect();
        const within = (part: number) => Math.min(1, Math.max(0, part));

        go(
            // The last hue is the first one again...
            Math.min(0.999, within((event.clientX - area.left) / area.width)),
            within(1 - (event.clientY - area.top) / area.height),
        );
    }

    function settle() {
        onTry(undefined);

        if (shown !== color) {
            onPick(shown);
        }
    }

    function move(event: KeyboardEvent) {
        const [across, up] = ARROWS[event.key] ?? [];

        if (across !== undefined && up !== undefined) {
            event.preventDefault();
            go((hue + across + 1) % 1, Math.min(1, Math.max(STEP, strength + up)));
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
            // Holding a key down is one change...
            onKeyUp={({ key }) => key in ARROWS && settle()}
            onBlur={() => {
                settle();
                setAim(undefined);
            }}
            onPointerDown={(event) => {
                event.currentTarget.setPointerCapture(event.pointerId);
                follow(event);
            }}
            onPointerMove={(event) =>
                event.currentTarget.hasPointerCapture(event.pointerId) && follow(event)
            }
            onPointerUp={settle}
            onPointerCancel={() => {
                setAim(undefined);
                onTry(undefined);
            }}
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
    /** While someone types. */
    const [typed, setTyped] = useState<string>();
    const text = typed ?? color;
    const read = readColor(text);

    function settle() {
        setTyped(undefined);

        if (read && read !== color) {
            onPick(read);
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
            onChange={({ target }) => setTyped(target.value)}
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
