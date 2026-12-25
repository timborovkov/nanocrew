import type { CSSProperties } from 'react';

/** Colours to start from. Someone can also pick any other. */
export const COLORS = [
    { name: 'Blue', value: '#4a5fd0' },
    { name: 'Sky', value: '#2a94c9' },
    { name: 'Teal', value: '#0d7a64' },
    { name: 'Green', value: '#74a83f' },
    { name: 'Amber', value: '#c98a1b' },
    { name: 'Orange', value: '#e0643c' },
    { name: 'Red', value: '#c93d4b' },
    { name: 'Pink', value: '#c2356b' },
    { name: 'Violet', value: '#8b5cf6' },
    { name: 'Slate', value: '#64748b' },
];

/** A colour as people see it: how light it is, how strong, and which hue, in degrees. */
export interface Tone {
    light: number;
    strong: number;
    hue: number;
}

/** What someone typed as a colour, written the way the server keeps it. */
export function readColor(text: string): string | undefined {
    const digits = /^#?([\da-f]{3}|[\da-f]{6})$/i.exec(text.trim())?.[1]?.toLowerCase();

    if (!digits) {
        return undefined;
    }

    return `#${digits.length === 3 ? [...digits].map((digit) => digit + digit).join('') : digits}`;
}

/** The colour as OKLCH, where the same lightness looks as light in every hue. */
export function toneOf(color: string): Tone {
    const [red, green, blue] = [1, 3, 5].map((at) =>
        linear(Number.parseInt(color.slice(at, at + 2), 16) / 255),
    ) as [number, number, number];
    const long = Math.cbrt(0.4122214708 * red + 0.5363325363 * green + 0.0514459929 * blue);
    const medium = Math.cbrt(0.2119034982 * red + 0.6806995451 * green + 0.1073969566 * blue);
    const short = Math.cbrt(0.0883024619 * red + 0.2817188376 * green + 0.6299787005 * blue);
    const a = 1.9779984951 * long - 2.428592205 * medium + 0.4505937099 * short;
    const b = 0.0259040371 * long + 0.7827717662 * medium - 0.808675766 * short;

    return {
        light: 0.2104542553 * long + 0.793617785 * medium - 0.0040720468 * short,
        strong: Math.hypot(a, b),
        hue: ((Math.atan2(b, a) * 180) / Math.PI + 360) % 360,
    };
}

function linear(part: number): number {
    return part <= 0.04045 ? part / 12.92 : ((part + 0.055) / 1.055) ** 2.4;
}

/** The colour at a place in the picker: a hue from 0 to 1, and how strong it is. */
export function colorAt(hue: number, strength: number): string {
    // Halfway between white and black is where a hue is at its strongest...
    const light = 0.52;
    const reach = strength * Math.min(light, 1 - light);
    const part = (at: number) => {
        const turn = (at + hue * 12) % 12;
        const value = light - reach * Math.max(-1, Math.min(turn - 3, 9 - turn, 1));

        return Math.round(value * 255)
            .toString(16)
            .padStart(2, '0');
    };

    return `#${part(0)}${part(8)}${part(4)}`;
}

/** Where a colour is in the picker. A grey has no hue, so it's at the start. */
export function placeOf(color: string): { hue: number; strength: number } {
    const parts = [1, 3, 5].map((at) => Number.parseInt(color.slice(at, at + 2), 16) / 255);
    const [red, green, blue] = parts as [number, number, number];
    const most = Math.max(...parts);
    const spread = most - Math.min(...parts);
    const light = most - spread / 2;

    if (spread === 0) {
        return { hue: 0, strength: 0 };
    }

    const sixth =
        most === red
            ? ((green - blue) / spread + 6) % 6
            : most === green
              ? (blue - red) / spread + 2
              : (red - green) / spread + 4;

    return { hue: sixth / 6, strength: spread / (1 - Math.abs(2 * light - 1)) };
}

/**
 * The two shades of a nano's colour that `tokens.css` mixes everything from. Only the hue and how strong
 * it is come from the colour, so text stays readable whichever someone picked.
 */
export function shadesOf(color: string): { lite: string; deep: string } {
    const { strong, hue } = toneOf(color);

    return {
        lite: colorOf({ light: 0.8, strong: Math.min(strong, 0.13), hue }),
        deep: colorOf({ light: 0.47, strong: Math.min(strong, 0.17), hue }),
    };
}

/**
 * The colour of a tone, or the strongest one a screen can show if it can't show that. A browser would
 * change such a tone in its own way, and Chromium gets it wrong while something fades.
 */
export function colorOf(tone: Tone): string {
    const parts = partsOf(tone);

    if (parts.some((part) => part < -0.0005 || part > 1.0005)) {
        return colorOf({ ...tone, strong: tone.strong - 0.002 });
    }

    return `#${parts
        .map((part) => Math.min(1, Math.max(0, part)))
        .map((part) => (part <= 0.0031308 ? part * 12.92 : 1.055 * part ** (1 / 2.4) - 0.055))
        .map((part) =>
            Math.round(part * 255)
                .toString(16)
                .padStart(2, '0'),
        )
        .join('')}`;
}

/** How much red, green and blue light there is in it. Below 0 or above 1 is more than a screen has. */
function partsOf({ light, strong, hue }: Tone): number[] {
    const a = strong * Math.cos((hue * Math.PI) / 180);
    const b = strong * Math.sin((hue * Math.PI) / 180);
    const long = (light + 0.3963377774 * a + 0.2158037573 * b) ** 3;
    const medium = (light - 0.1055613458 * a - 0.0638541728 * b) ** 3;
    const short = (light - 0.0894841775 * a - 1.291485548 * b) ** 3;

    return [
        4.0767416621 * long - 3.3077115913 * medium + 0.2309699292 * short,
        -1.2684380046 * long + 2.6097574011 * medium - 0.3413193965 * short,
        -0.0041960863 * long - 0.7034186147 * medium + 1.707614701 * short,
    ];
}

/** Gives everything inside an element this nano's colours, for the classes `tinted` and `face`. */
export function tint(color: string): CSSProperties {
    const { lite, deep } = shadesOf(color);

    return { '--lite': lite, '--deep': deep } as CSSProperties;
}
