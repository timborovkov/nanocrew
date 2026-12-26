import { expect, onTestFinished, test } from 'bun:test';

import { isGivingUp, SPEAK, whyNotYet } from '@/lib/speaking';

test('words that wait say why', () => {
    const sending = { text: 'Hi', picks: [], mentions: [], replies: [] };

    expect(whyNotYet({ preparing: 0 }, false)).toBeUndefined();
    expect(whyNotYet({ preparing: 0, sending }, false)).toContain('still on its way');
    expect(whyNotYet({ preparing: 1 }, false)).toContain('files');
    expect(whyNotYet({ preparing: 0 }, true)).toContain('typing');
});

test('Escape gives up wherever the focus is, unless something else took it', () => {
    /** Something on the page, inside whatever these say. */
    class Thing {
        constructor(private readonly inside: string[] = []) {}
        closest = (what: string) => (this.inside.some((one) => what.includes(one)) ? this : null);
    }

    const before = Object.getOwnPropertyDescriptor(globalThis, 'Element');
    Object.defineProperty(globalThis, 'Element', { value: Thing, configurable: true });
    onTestFinished(() => {
        if (before) {
            Object.defineProperty(globalThis, 'Element', before);
        } else {
            Reflect.deleteProperty(globalThis, 'Element');
        }
    });

    const press = (target: Thing, defaultPrevented = false, key = 'Escape') =>
        isGivingUp({
            key,
            target,
            defaultPrevented,
            isComposing: false,
        } as unknown as KeyboardEvent);

    expect(press(new Thing())).toBe(true);
    expect(press(new Thing(), false, 'Enter')).toBe(false);
    expect(press(new Thing(), true)).toBe(false);
    expect(press(new Thing(['role=dialog']))).toBe(false);
    // The microphone is disabled while it's written down, and takes every key...
    expect(press(new Thing([`"${SPEAK}"`]), true)).toBe(true);
});
