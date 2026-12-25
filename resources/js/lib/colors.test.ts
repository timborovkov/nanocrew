import { expect, test } from 'bun:test';

import { colorAt, colorOf, COLORS, placeOf, readColor, shadesOf, toneOf } from '@/lib/colors';

test('a typed colour is read in the ways people write one', () => {
    expect(readColor(' #12AB9f ')).toBe('#12ab9f');
    expect(readColor('12ab9f')).toBe('#12ab9f');
    expect(readColor('#1af')).toBe('#11aaff');

    for (const text of ['', 'red', '#12ab9', '#12ab9fff', '#12ab9g', 'url(#123456)']) {
        expect(readColor(text)).toBeUndefined();
    }
});

test('the picker finds its way back to a colour it gave', () => {
    for (const hue of [0, 0.1, 0.34, 0.5, 0.72, 0.99]) {
        for (const strength of [0.2, 0.6, 1]) {
            const place = placeOf(colorAt(hue, strength));

            expect(place.hue).toBeCloseTo(hue, 1);
            expect(place.strength).toBeCloseTo(strength, 1);
        }
    }

    expect(placeOf('#808080')).toEqual({ hue: 0, strength: 0 });
});

test('a colour is measured the way CSS does it', () => {
    const { light, strong, hue } = toneOf('#ff0000');

    expect(light).toBeCloseTo(0.628, 2);
    expect(strong).toBeCloseTo(0.258, 2);
    expect(hue).toBeCloseTo(29.2, 0);
    expect(toneOf('#ffffff').strong).toBeCloseTo(0, 3);
});

test('every colour gives shades that are equally light and keep its hue', () => {
    const picked = [
        ...COLORS.map(({ value }) => value),
        '#000000',
        '#ffffff',
        '#ffff00',
        '#0000ff',
    ];

    for (const color of picked) {
        const { lite, deep } = shadesOf(color);

        expect(lite).toMatch(/^#[\da-f]{6}$/);
        expect(deep).toMatch(/^#[\da-f]{6}$/);
        expect(toneOf(lite).light).toBeCloseTo(0.8, 2);
        expect(toneOf(deep).light).toBeCloseTo(0.47, 2);

        if (toneOf(color).strong > 0.05) {
            const apart = Math.abs(toneOf(lite).hue - toneOf(color).hue);

            expect(Math.min(apart, 360 - apart)).toBeLessThan(3);
        }
    }
});

test('words can be read on every nano’s colour', () => {
    const hues = Array.from({ length: 24 }, (_, at) => colorAt(at / 24, 1));

    // The mixes of `chat-user` in tokens.css, with the text of each theme...
    for (const color of [...hues, ...COLORS.map(({ value }) => value), '#808080']) {
        const { lite, deep } = shadesOf(color);

        expect(contrast('#15171a', mixed(lite, 0.42, '#ffffff'))).toBeGreaterThan(7);
        expect(contrast('#f1f2f4', mixed(deep, 0.62, '#0f1012'))).toBeGreaterThan(7);
    }
});

function channels(color: string): number[] {
    return [1, 3, 5].map((at) => Number.parseInt(color.slice(at, at + 2), 16));
}

/** As `color-mix(in srgb, …)` does it. */
function mixed(color: string, share: number, ground: string): string {
    const under = channels(ground);
    const parts = channels(color).map((part, at) =>
        Math.round(part * share + (under[at] ?? 0) * (1 - share)),
    );

    return `#${parts.map((part) => part.toString(16).padStart(2, '0')).join('')}`;
}

function contrast(one: string, other: string): number {
    const [dark = 0, light = 0] = [brightnessOf(one), brightnessOf(other)].toSorted(
        (a, b) => a - b,
    );

    return (light + 0.05) / (dark + 0.05);
}

/** How much light a colour gives, as WCAG measures it for contrast. */
function brightnessOf(color: string): number {
    const [red = 0, green = 0, blue = 0] = channels(color)
        .map((part) => part / 255)
        .map((part) => (part <= 0.04045 ? part / 12.92 : ((part + 0.055) / 1.055) ** 2.4));

    return 0.2126 * red + 0.7152 * green + 0.0722 * blue;
}

test('a tone goes to a colour and back', () => {
    for (const { value } of COLORS) {
        expect(colorOf(toneOf(value))).toBe(value);
    }
});
