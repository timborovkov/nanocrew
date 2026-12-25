import { expect, test } from 'bun:test';

import { outlineOf } from '@/lib/qr';

test('a code has an empty edge that cameras need', async () => {
    const { size, path } = await outlineOf('https://nanos.example.com');
    const dark = [...path.matchAll(/M(\d+) (\d+)/g)].flatMap(([, x, y]) => [Number(x), Number(y)]);

    expect(dark.length).toBeGreaterThan(400);
    expect(Math.min(...dark)).toBe(4);
    expect(Math.max(...dark)).toBe(size - 5);
});
