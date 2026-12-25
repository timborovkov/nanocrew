import { afterAll, beforeEach, expect, test } from 'bun:test';

import { followPointer } from '@/lib/drag';

const real = Object.getOwnPropertyDescriptor(globalThis, 'window');

let browser: EventTarget;
let card: EventTarget;
let log: string[];

beforeEach(() => {
    browser = new EventTarget();
    card = new EventTarget();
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

function pointer(type: string, pointerType: string, y: number): PointerEvent {
    const event = new Event(type, { cancelable: true });

    return Object.assign(event, { pointerType, pointerId: 1, clientX: 0, clientY: y }) as never;
}

function press(pointerType: string): void {
    followPointer(pointer('pointerdown', pointerType, 0), card as Element, {
        onStart: () => log.push('start'),
        onMove: (_, y) => log.push(`at ${y}`),
        onEnd: (isDropped) => log.push(isDropped ? 'dropped' : 'called off'),
    });
}

const move = (pointerType: string, y: number) =>
    browser.dispatchEvent(pointer('pointermove', pointerType, y));
const scrolls = () => card.dispatchEvent(new Event('touchmove', { cancelable: true }));

test('a finger that moves at once scrolls, and picks up nothing', async () => {
    press('touch');
    move('touch', 20);
    expect(scrolls()).toBe(true);
    await Bun.sleep(350);
    move('touch', 60);
    expect(scrolls()).toBe(true);
    browser.dispatchEvent(pointer('pointerup', 'touch', 60));
    expect(log).toEqual([]);
});

test('a finger that rests first picks it up, and then nothing scrolls', async () => {
    press('touch');
    move('touch', 3);
    await Bun.sleep(350);
    move('touch', 60);
    expect(scrolls()).toBe(false);
    browser.dispatchEvent(pointer('pointerup', 'touch', 60));
    expect(log).toEqual(['start', 'at 0', 'at 60', 'dropped']);
});

test('a mouse drags once it moves, and Escape calls it off', () => {
    press('mouse');
    move('mouse', 3);
    expect(log).toEqual([]);
    move('mouse', 20);
    browser.dispatchEvent(Object.assign(new Event('keydown'), { key: 'Escape' }));
    move('mouse', 40);
    expect(log).toEqual(['start', 'at 20', 'called off']);
});
