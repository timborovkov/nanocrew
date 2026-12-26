import { expect, test } from 'bun:test';

import { placeFor } from '@/lib/selection';

const box = (top: number, bottom: number, left: number, width: number) => ({
    top,
    bottom,
    left,
    width,
});

test('the button is above the words, or under them where there’s no room', () => {
    const message = box(100, 500, 50, 600);

    expect(placeFor(box(200, 260, 90, 300), message, 60)).toEqual({
        top: 100,
        left: 40,
        isBelow: false,
    });
    expect(placeFor(box(80, 260, 90, 300), message, 60)).toEqual({
        top: 160,
        left: 40,
        isBelow: true,
    });
});

test('the button never sticks out on the right', () => {
    const words = box(200, 220, 640, 10);

    expect(placeFor(words, box(100, 500, 50, 600), 60).left).toBe(520);
    // It's wider than this message...
    expect(placeFor(words, box(190, 230, 620, 40), 60).left).toBe(-40);
});
