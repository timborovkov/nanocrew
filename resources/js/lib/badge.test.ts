import { afterEach, expect, test } from 'bun:test';

import { showBadge } from '@/lib/badge';

const own = Object.getOwnPropertyDescriptor(globalThis, 'navigator');

function browser(navigator: object) {
    Object.defineProperty(globalThis, 'navigator', { configurable: true, value: navigator });
}

afterEach(() => {
    if (own) {
        Object.defineProperty(globalThis, 'navigator', own);
    }
});

test('the icon has the number of what waits, and nothing once that is done', () => {
    const shown: number[] = [];

    browser({
        setAppBadge: (count: number) => Promise.resolve(void shown.push(count)),
        clearAppBadge: () => Promise.resolve(void shown.push(0)),
    });
    showBadge(3);
    showBadge(0);

    expect(shown).toEqual([3, 0]);
});

test('a browser without one, or that refuses, is fine', async () => {
    browser({});
    expect(() => showBadge(3)).not.toThrow();

    browser({ setAppBadge: () => Promise.reject(new Error('Not allowed')) });
    showBadge(3);
    await Bun.sleep(0);
});
