import { afterEach, expect, test } from 'bun:test';

import { keep, kept } from '@/lib/kept';

afterEach(() => {
    Reflect.deleteProperty(globalThis, 'localStorage');
});

test('what is chosen lasts as long as the page when nothing may be kept', () => {
    Object.defineProperty(globalThis, 'localStorage', {
        configurable: true,
        get: () => {
            throw new Error('SecurityError');
        },
    });

    expect(kept('localStorage', 'theme')).toBeNull();
    keep('localStorage', 'theme', 'dark');
    expect(kept('localStorage', 'theme')).toBe('dark');
});

test('what the browser keeps comes first', () => {
    const saved = new Map([['theme', 'light']]);
    Object.defineProperty(globalThis, 'localStorage', {
        configurable: true,
        value: {
            getItem: (name: string) => saved.get(name) ?? null,
            setItem: (name: string, value: string) => saved.set(name, value),
        },
    });

    expect(kept('localStorage', 'theme')).toBe('light');
    keep('localStorage', 'theme', 'dark');
    expect(saved.get('theme')).toBe('dark');
});
