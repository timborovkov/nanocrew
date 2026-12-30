import { expect, test } from 'bun:test';

import { isSend } from '@/lib/touch';

const press = (more: object = {}) => ({
    key: 'Enter',
    shiftKey: false,
    ctrlKey: false,
    metaKey: false,
    nativeEvent: { isComposing: false },
    ...more,
});

test('Enter sends with a keyboard, but not a new line or a word of an input method', () => {
    expect(isSend(press(), false)).toBe(true);
    expect(isSend(press({ shiftKey: true }), false)).toBe(false);
    expect(isSend(press({ nativeEvent: { isComposing: true } }), false)).toBe(false);
    expect(isSend(press({ key: 'a' }), false)).toBe(false);
});

test('on a phone Enter starts a new line, and a keyboard beside it can still send', () => {
    expect(isSend(press(), true)).toBe(false);
    expect(isSend(press({ ctrlKey: true }), true)).toBe(true);
    expect(isSend(press({ metaKey: true }), true)).toBe(true);
});
