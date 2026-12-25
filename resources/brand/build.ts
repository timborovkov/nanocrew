/**
 * Makes every logo and icon file from the three drawings in `source/`. Run it with `bun run brand`.
 */
import { Resvg } from '@resvg/resvg-js';

// The same as the app's text, light and dark.
const INK = '#15171a';
const PAPER = '#f1f2f4';

const here = import.meta.dir;
const icons = `${here}/../../public/icons`;

const [mark, word, tagline] = await Promise.all(['mark', 'word', 'tagline'].map(outlineOf));

/** The colour of the mark and of the word, by what the file's name ends in. */
const versions: Record<string, [mark: string, word: string]> = {
    '': [INK, INK],
    '-on-dark': [PAPER, PAPER],
    '-black': ['#000', '#000'],
    '-white': ['#fff', '#fff'],
};

await Promise.all(
    Object.entries(versions).flatMap(([suffix, [markColor, wordColor]]) => [
        save(`mark${suffix}`, '0 0 160 160', path(mark, markColor)),
        save(`wordmark${suffix}`, '0 -2 617 104', path(word, wordColor)),
        save(
            `logo${suffix}`,
            '0 0 822 160',
            path(mark, markColor) + path(word, wordColor, 'translate(205 30)'),
        ),
        save(
            `logo-stacked${suffix}`,
            '0 0 617 402',
            path(mark, markColor, 'translate(188.5) scale(1.5)') +
                path(word, wordColor, 'translate(0 300)'),
        ),
    ]),
);

// The app draws it inline, so it has the right colour from the first paint...
await Bun.write(
    `${here}/../js/lib/logo.ts`,
    `// Made by resources/brand/build.ts.\nexport const MARK =\n    '${mark}';\nexport const WORD =\n    '${word}';\n`,
);

await Bun.write(
    `${icons}/icon.svg`,
    svg(
        '0 0 160 160',
        `<style>path{fill:${INK}}@media (prefers-color-scheme:dark){path{fill:${PAPER}}}</style><path d="${mark}"/>`,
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
                path(mark, PAPER, 'translate(792 240) scale(2.5)'),
            1280,
            640,
        ),
    ),
);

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

/** The mark alone, in the middle of a square. */
function square(size: number, inner: number, color: string, behind = ''): string {
    const edge = (size - inner) / 2;

    return svg(
        `0 0 ${size} ${size}`,
        behind + path(mark, color, `translate(${edge} ${edge}) scale(${inner / 160})`),
        size,
    );
}

/** An app's icon. Without rounded corners it fills the square, for systems that cut their own. */
function tile(size: number, inner: number, radius = 0): string {
    const ground = `<rect width="${size}" height="${size}" rx="${radius}" fill="${INK}"/>`;

    return square(size, inner, PAPER, ground);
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
