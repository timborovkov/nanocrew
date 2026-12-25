import { expect, test } from 'bun:test';

import { covered } from '@/lib/keyboard';

test('a keyboard covers what is missing from view', () => {
    expect(covered(844, { height: 508.4, scale: 1 })).toBe(336);
});

test('nothing covers a page that is all in view, or that has a small bar over it', () => {
    expect(covered(844, { height: 844, scale: 1 })).toBe(0);
    expect(covered(844, { height: 794, scale: 1 })).toBe(0);
    expect(covered(700, { height: 760, scale: 1 })).toBe(0);
});

test('zooming in is not a keyboard', () => {
    expect(covered(844, { height: 422, scale: 2 })).toBe(0);
});
