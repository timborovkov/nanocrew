import { afterEach, beforeEach, expect, test } from 'bun:test';

import { oncePerFrame } from '@/lib/once-per-frame';

const { document, requestAnimationFrame } = globalThis;
const page = { hidden: false };
let frames: (() => void)[] = [];

beforeEach(() => {
    frames = [];
    page.hidden = false;
    Object.assign(globalThis, {
        document: page,
        requestAnimationFrame: (frame: () => void) => frames.push(frame),
    });
});

afterEach(() => {
    Object.assign(globalThis, { document, requestAnimationFrame });
});

function draw() {
    frames.splice(0).forEach((frame) => frame());
}

test('all that asked before a frame count once', () => {
    let runs = 0;
    const ask = oncePerFrame(() => runs++);

    ask();
    ask();
    expect(runs).toBe(0);

    draw();
    expect(runs).toBe(1);

    ask();
    draw();
    expect(runs).toBe(2);
});

test('a page in the background doesn’t wait for a frame that never comes', () => {
    let runs = 0;
    const ask = oncePerFrame(() => runs++);

    ask();
    page.hidden = true;
    ask();
    expect(runs).toBe(1);

    // The one it had asked for comes once someone looks again, with nothing left to do...
    draw();
    expect(runs).toBe(1);
});
