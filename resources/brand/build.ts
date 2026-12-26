/**
 * Makes every logo and icon file from the four drawings in `source/`. Run it with `bun run brand`.
 */
import { Resvg } from '@resvg/resvg-js';

// The same as the app's text, light and dark.
const INK = '#15171a';
const PAPER = '#f1f2f4';
// The light in the doorway.
const LIGHT = '#ffc72e';

const here = import.meta.dir;
const icons = `${here}/../../public/icons`;

const [mark, word, tagline, light] = await Promise.all(
    ['mark', 'word', 'tagline', 'light'].map(outlineOf),
);
// The big n, and the small one in its doorway, which stands in the light and so is always dark.
const [big, small] = mark?.split(/(?<=z)(?=M)/) ?? [];

/** How the mark is drawn, and the colour of the word, by what the file's name ends in. */
const versions: Record<string, [mark: (transform?: string) => string, word: string]> = {
    '': [(transform) => lit(INK, transform), INK],
    '-on-dark': [(transform) => lit(PAPER, transform), PAPER],
    // Yellow on yellow would be gone, so there the light is white...
    '-on-yellow': [(transform) => lit(INK, transform, '#fff'), INK],
    '-ink': [(transform) => path(mark, INK, transform), INK],
    '-paper': [(transform) => path(mark, PAPER, transform), PAPER],
    '-black': [(transform) => path(mark, '#000', transform), '#000'],
    '-white': [(transform) => path(mark, '#fff', transform), '#fff'],
};

await Promise.all(
    Object.entries(versions).flatMap(([suffix, [draw, wordColor]]) => [
        save(`mark${suffix}`, '0 0 160 160', draw()),
        save(`logo${suffix}`, '0 0 822 160', draw() + path(word, wordColor, 'translate(205 30)')),
        save(
            `logo-stacked${suffix}`,
            '0 0 617 402',
            draw('translate(188.5) scale(1.5)') + path(word, wordColor, 'translate(0 300)'),
        ),
    ]),
);

// The name has no light in it, so it needs no version without.
await Promise.all(
    ['', '-on-dark', '-black', '-white'].map((suffix) =>
        save(`wordmark${suffix}`, '0 -2 617 104', path(word, versions[suffix]?.[1] ?? INK)),
    ),
);

// The app draws it inline, so it has the right colour from the first paint...
await Bun.write(
    `${here}/../js/lib/logo.ts`,
    `// Made by resources/brand/build.ts.\nexport const MARK =\n    '${mark}';\nexport const WORD =\n    '${word}';\nexport const LIGHT = '${light}';\n`,
);

await Bun.write(
    `${icons}/icon.svg`,
    svg(
        '0 0 160 160',
        `<style>.big{fill:${INK}}@media (prefers-color-scheme:dark){.big{fill:${PAPER}}}</style>` +
            `${path(light, LIGHT)}<path class="big" d="${big}"/>${path(small, INK)}`,
    ),
);

// The mark's grid has 16 steps, so at any multiple of 16 its edges are sharp...
await Bun.write(`${icons}/192.png`, png(tile(192, 96, 42)));
await Bun.write(`${icons}/512.png`, png(tile(512, 256, 112)));
await Bun.write(`${icons}/maskable.png`, png(tile(512, 256)));
await Bun.write(`${icons}/apple-touch.png`, png(tile(180, 96)));
await Bun.write(`${icons}/badge.png`, png(square(96, 80, '#fff')));
// Teams wants one in colour, and one that's only white lines...
const teams = `${here}/../teams`;
await Bun.write(`${teams}/color.png`, png(tile(192, 96)));
await Bun.write(`${teams}/outline.png`, png(square(32, 32, '#fff')));
// It can't tell a dark tab from a light one, so it brings its own ground...
await Bun.write(
    `${here}/../../public/favicon.ico`,
    ico([
        [16, png(tile(16, 12, 3))],
        [32, png(tile(32, 16, 7))],
        [48, png(tile(48, 32, 10))],
    ]),
);

await Bun.write(
    `${here}/social.png`,
    png(
        svg(
            '0 0 1280 640',
            `<rect width="1280" height="640" fill="${INK}"/>` +
                path(word, PAPER, 'translate(88 240)') +
                path(tagline, PAPER, 'translate(90 390) scale(1.1)') +
                lit(PAPER, 'translate(792 240) scale(2.5)'),
            1280,
            640,
        ),
    ),
);

/**
 * The mark with the light on: the big n in a colour, and the small one in front of the light. The light
 * goes on a little under the big n, or a thin line would show between them at odd sizes.
 */
function lit(color: string, transform?: string, shine = LIGHT): string {
    const drawing = path(light, shine) + path(big, color) + path(small, INK);

    return transform ? `<g transform="${transform}">${drawing}</g>` : drawing;
}

async function outlineOf(name: string): Promise<string> {
    const drawing = await Bun.file(`${here}/source/${name}.svg`).text();
    const outline = drawing.match(/ d="([^"]+)"/)?.[1];

    if (!outline) {
        throw new Error(`source/${name}.svg has no path`);
    }

    return outline;
}

function path(d: string | undefined, fill: string, transform?: string): string {
    return `<path fill="${fill}"${transform ? ` transform="${transform}"` : ''} d="${d}"/>`;
}

function svg(viewBox: string, content: string, width?: number, height = width): string {
    const size = width ? ` width="${width}" height="${height}"` : '';

    return `<svg xmlns="http://www.w3.org/2000/svg"${size} viewBox="${viewBox}">${content}</svg>\n`;
}

async function save(name: string, viewBox: string, content: string): Promise<void> {
    const [, , width, height] = viewBox.split(' ').map(Number);

    await Bun.write(`${here}/${name}.svg`, svg(viewBox, content, width, height));
}

/** Where the mark goes to be in the middle of a square. */
function middle(size: number, inner: number): string {
    const edge = (size - inner) / 2;

    return `translate(${edge} ${edge}) scale(${inner / 160})`;
}

/** The mark alone in one colour, for systems that only take that. */
function square(size: number, inner: number, color: string): string {
    return svg(`0 0 ${size} ${size}`, path(mark, color, middle(size, inner)), size);
}

/** An app's icon. Without rounded corners it fills the square, for systems that cut their own. */
function tile(size: number, inner: number, radius = 0): string {
    const ground = `<rect width="${size}" height="${size}" rx="${radius}" fill="${INK}"/>`;

    return svg(`0 0 ${size} ${size}`, ground + lit(PAPER, middle(size, inner)), size);
}

function png(drawing: string): Buffer {
    return new Resvg(drawing).render().asPng();
}

/** An .ico file is a list of pictures: a header, 16 bytes about each, then the pictures. */
function ico(pictures: [size: number, png: Buffer][]): Buffer {
    const header = Buffer.alloc(6 + 16 * pictures.length);
    let offset = header.length;

    header.writeUInt16LE(1, 2);
    header.writeUInt16LE(pictures.length, 4);

    for (const [index, [size, picture]] of pictures.entries()) {
        const at = 6 + 16 * index;

        header.writeUInt8(size, at);
        header.writeUInt8(size, at + 1);
        header.writeUInt16LE(1, at + 4);
        header.writeUInt16LE(32, at + 6);
        header.writeUInt32LE(picture.length, at + 8);
        header.writeUInt32LE(offset, at + 12);
        offset += picture.length;
    }

    return Buffer.concat([header, ...pictures.map(([, picture]) => picture)]);
}
