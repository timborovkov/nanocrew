import { afterEach, beforeEach, expect, spyOn, test } from 'bun:test';

import { oncePerFrame } from '@/lib/once-per-frame';
import { watchTyping } from '@/lib/typing';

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

test('where drawing takes long, the page is left alone for a while', () => {
    // Later than whatever another test typed, and whole, so nothing is lost when times are subtracted...
    let now = Math.ceil(performance.now()) + 1000;
    let runs = 0;
    const timers: { run: () => void; wait: number }[] = [];
    const clock = spyOn(performance, 'now').mockImplementation(() => now);
    const timer = spyOn(globalThis, 'setTimeout').mockImplementation(((run: () => void, wait = 0) =>
        timers.push({ run, wait })) as unknown as typeof setTimeout);

    try {
        const ask = oncePerFrame(() => runs++);
        const spend = (time: number) => {
            ask();
            timers.splice(0).forEach(({ run }) => run());
            draw();
            now += time;
            timers.splice(0).forEach(({ run }) => run());
        };

        spend(40);
        ask();
        ask();
        draw();
        expect(runs).toBe(1);
        expect(timers.map(({ wait }) => wait)).toEqual([80]);

        // What came meanwhile is shown together...
        now += 80;
        timers.splice(0).forEach(({ run }) => run());
        timers.splice(0).forEach(({ run }) => run());
        draw();
        expect(runs).toBe(2);

        // Never so long that it seems to have stopped...
        now += 1000;
        timers.splice(0).forEach(({ run }) => run());
        now += 1000;
        spend(5000);
        ask();
        expect(timers.map(({ wait }) => wait)).toEqual([250]);
    } finally {
        clock.mockRestore();
        timer.mockRestore();
    }
});

test('what takes long to draw waits while someone types', async () => {
    const typing = new EventTarget();
    let runs = 0;
    const ask = oncePerFrame(() => {
        runs += 1;
        Bun.sleepSync(20);
    });

    watchTyping(typing);
    ask();
    draw();
    await Bun.sleep(100);

    typing.dispatchEvent(new Event('input'));
    ask();
    await Bun.sleep(100);
    draw();
    expect(runs).toBe(1);

    await Bun.sleep(500);
    draw();
    expect(runs).toBe(2);
});
