import { expect, test } from 'bun:test';

import { MARK, WORD } from '@/lib/logo';

/** The big n, and the small one in its doorway, which have a colour each when the light is on. */
const PARTS = MARK.split(/(?<=z)(?=M)/);

const root = `${import.meta.dir}/../../..`;

function read(name: string): Promise<string> {
    return Bun.file(`${root}/${name}`).text();
}

/** The light and the dark value of a colour. */
function valuesOf(name: string, css: string): string[] {
    return [...css.matchAll(new RegExp(`\\s--${name}: (#\\w+);`, 'g'))].map(
        ([, color]) => color ?? '',
    );
}

test('the app draws the same logo as the files', async () => {
    expect(await read('resources/brand/source/mark.svg')).toContain(MARK);
    expect(await read('resources/brand/source/word.svg')).toContain(WORD);
    expect(await read('public/icons/icon.svg')).toContain(MARK);
    expect(await read('public/sw.js')).toContain(MARK);
    expect(await read('resources/views/app.html')).toContain(MARK);

    expect(await read('resources/brand/logo-black.svg')).toContain(MARK);
    expect(await read('resources/brand/logo.svg')).toContain(WORD);
    expect(PARTS).toHaveLength(2);

    const tokens = await read('resources/css/tokens.css');
    const [doorway = 'none'] = valuesOf('logo-doorway', tokens);
    const [byDay = 'none', atNight = 'none'] = valuesOf('logo-nano', tokens);
    const [, small = 'none'] = PARTS;

    const onLight = await read('resources/brand/logo.svg');
    expect(onLight).toContain(`fill="${doorway}"`);
    expect(onLight).toContain(`fill="${byDay}" d="${small}"`);

    const onDark = await read('resources/brand/logo-on-dark.svg');
    expect(onDark).toContain(`fill="${atNight}" d="${small}"`);
});

test('what can’t use the app’s styles has the same colours', async () => {
    const tokens = await read('resources/css/tokens.css');
    const [light, dark] = valuesOf('background', tokens);
    const offline = await read('public/sw.js');

    for (const name of ['background', 'foreground', 'muted-foreground']) {
        expect(valuesOf(name, tokens)).toHaveLength(2);
        expect(valuesOf(name, offline)).toEqual(valuesOf(name, tokens));
    }

    const icon = await read('public/icons/icon.svg');
    expect([...icon.matchAll(/fill:(#\w+)/g)].map(([, color]) => color ?? '')).toEqual(
        valuesOf('foreground', tokens),
    );

    expect(await read('resources/views/app.html')).toContain(
        `content="${dark}" data-light="${light}" data-dark="${dark}"`,
    );
    expect(JSON.parse(await read('public/manifest.webmanifest'))).toMatchObject({
        background_color: light,
        theme_color: light,
    });
});
