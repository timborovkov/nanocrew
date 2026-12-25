import { expect, test } from 'bun:test';

import { MARK, WORD } from '@/lib/logo';

const root = `${import.meta.dir}/../../..`;

function read(name: string): Promise<string> {
    return Bun.file(`${root}/${name}`).text();
}

test('the app draws the same logo as the files', async () => {
    expect(await read('resources/brand/source/mark.svg')).toContain(MARK);
    expect(await read('resources/brand/source/word.svg')).toContain(WORD);
    expect(await read('public/icons/icon.svg')).toContain(MARK);
    expect(await read('public/sw.js')).toContain(MARK);

    const logo = await read('resources/brand/logo.svg');
    expect(logo).toContain(MARK);
    expect(logo).toContain(WORD);
});

test('the app uses the same two oranges as the files', async () => {
    const tokens = await read('resources/css/tokens.css');
    const icon = await read('public/icons/icon.svg');

    const inApp = [...tokens.matchAll(/--logo: (#\w+);/g)].map(([, color]) => color);
    const inIcon = [...icon.matchAll(/fill:(#\w+)/g)].map(([, color]) => color);

    expect(inApp).toHaveLength(2);
    expect(inApp).toEqual(inIcon);

    // The page for no connection can't use the app's styles...
    const worker = await read('public/sw.js');
    const offline = [...worker.matchAll(/--logo: (#\w+);/g)].map(([, color]) => color);

    expect(offline).toEqual(inApp);
});
