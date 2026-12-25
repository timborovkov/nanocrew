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

    const logo = await read('resources/brand/logo.svg');
    expect(logo).toContain(MARK);
    expect(logo).toContain(WORD);
});
