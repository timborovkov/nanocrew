import { expect, test } from 'bun:test';

import { hasRoom } from '@/lib/still';

const box = {
    scrollTop: 0,
    scrollLeft: 0,
    scrollHeight: 500,
    scrollWidth: 300,
    clientHeight: 200,
    clientWidth: 300,
};
const list = (scrollTop: number) => ({
    part: { ...box, scrollTop },
    overflowX: 'auto',
    overflowY: 'auto',
});

test('a list scrolls until its end, and then nothing moves', () => {
    expect(hasRoom([list(0)], 0, -10)).toBe(true);
    expect(hasRoom([list(0)], 0, 10)).toBe(false);
    expect(hasRoom([list(300)], 0, -10)).toBe(false);
    expect(hasRoom([list(300)], 0, 10)).toBe(true);
});

test('a finger that goes sideways needs something that scrolls sideways', () => {
    const table = { ...list(0), part: { ...box, scrollWidth: 900 } };

    expect(hasRoom([list(100)], -20, 5)).toBe(false);
    expect(hasRoom([table], -20, 5)).toBe(true);
});

test('a short text box passes a drag on to the list around it', () => {
    const short = { ...list(0), part: { ...box, scrollHeight: 200 } };

    expect(hasRoom([short], 0, -10)).toBe(false);
    expect(hasRoom([short, list(100)], 0, -10)).toBe(true);
});

test('what only hides its overflow never scrolls', () => {
    expect(hasRoom([{ ...list(100), overflowY: 'hidden' }], 0, -10)).toBe(false);
});
