import { afterAll, beforeEach, expect, test } from 'bun:test';

import { followSwipe } from '@/lib/swipe';

const real = Object.getOwnPropertyDescriptor(globalThis, 'window');

let browser: EventTarget;
let log: string[];

beforeEach(() => {
    browser = new EventTarget();
    log = [];
    Object.assign(globalThis, { window: browser });
});

afterAll(() => {
    if (real) {
        Object.defineProperty(globalThis, 'window', real);
    } else {
        Reflect.deleteProperty(globalThis, 'window');
    }
});

function touch(type: string, clientX: number, clientY: number, timeStamp = 0): PointerEvent {
    const event = new Event(type, { cancelable: true });

    Object.defineProperty(event, 'timeStamp', { value: timeStamp });

    return Object.assign(event, { pointerId: 1, clientX, clientY }) as never;
}

const send = (...event: Parameters<typeof touch>) => browser.dispatchEvent(touch(...event));

function press(options: Parameters<typeof followSwipe>[1]): void {
    followSwipe(touch('pointerdown', 0, 0), options, {
        onStart: () => log.push('start'),
        onMove: (pulled) => log.push(`at ${pulled}`),
        onEnd: (pulled, speed) => log.push(`let go at ${pulled}, ${speed.toFixed(1)}`),
        onCancel: () => log.push('called off'),
        onTap: () => log.push('tapped'),
    });
}

test('it goes along with a finger from where it was sure', () => {
    press({ toward: 'right' });
    send('pointermove', 4, 0, 0);
    send('pointermove', 12, 1, 10);
    send('pointermove', 52, 2, 30);
    send('pointerup', 52, 2, 40);

    expect(log).toEqual(['start', 'at 0', 'at 40', 'let go at 40, 2.0']);
});

test('a finger that goes another way scrolls, and what comes later is not ours', () => {
    press({ toward: 'right' });
    send('pointermove', 9, 12);
    send('pointermove', 90, 12);
    send('pointerup', 90, 12);

    press({ toward: 'left' });
    send('pointermove', 20, 0);
    send('pointerup', 20, 0);

    expect(log).toEqual([]);
});

test('what is pulled open can be pushed back, but not past its place', () => {
    press({ toward: 'left', from: 100, bothWays: true });
    send('pointermove', 10, 0, 0);
    send('pointermove', 70, 0, 100);
    send('pointermove', 200, 0, 200);
    send('pointerup', 200, 0, 400);

    // It rested before it let go, so it wasn't fast...
    expect(log).toEqual(['start', 'at 100', 'at 40', 'at 0', 'let go at 0, 0.0']);
});

test('the browser can take over, and a tap is no pull', () => {
    press({ toward: 'down' });
    send('pointermove', 0, 30);
    send('pointercancel', 0, 30);
    press({ toward: 'down' });
    send('pointerup', 0, 2);

    expect(log).toEqual(['start', 'at 0', 'called off', 'tapped']);
});

test('letting go of what was pulled is no click, nor the mouse that browsers act out', () => {
    press({ toward: 'right' });
    send('pointermove', 30, 0);
    send('pointerup', 30, 0);

    const click = Object.assign(new Event('click', { cancelable: true }), { detail: 1 });
    browser.dispatchEvent(click);

    expect(click.defaultPrevented).toBe(true);
});
