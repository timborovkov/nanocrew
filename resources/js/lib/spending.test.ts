import { expect, test } from 'bun:test';

import { left, onHold, progress, readLimit } from '@/lib/spending';

test('an amount can be typed in many ways', () => {
    expect(readLimit('20')).toBe(20);
    expect(readLimit(' $ 20.50 ')).toBe(20.5);
    expect(readLimit('20,5')).toBe(20.5);
    expect(readLimit('1,000')).toBe(1000);
    expect(readLimit('1,234.56')).toBe(1234.56);
    expect(readLimit(' ')).toBeNull();
});

test('what isn’t an amount is not guessed at', () => {
    for (const text of ['0', '-5', 'twenty', '1.234', '1e5', '1,2,3', '2000000']) {
        expect(readLimit(text)).toBeUndefined();
    }
});

test('a limit says how much of it is used', () => {
    expect(progress(5, 20)).toEqual({ text: '$5.00 of $20.00 this month', percent: 25 });
    expect(progress(25, 20).percent).toBe(100);
});

test('what is left is never less than nothing', () => {
    expect(left(5, 20)).toEqual({ text: '$15.00 left of $20.00', percent: 25 });
    expect(left(25, 20)).toEqual({ text: '$0.00 left of $20.00', percent: 100 });
});

test('nothing is said unless something is held back', () => {
    expect(onHold('paused')).toContain('paused');
    expect(onHold('spent')).toContain('limit');
    expect(onHold(null)).toBeUndefined();
    expect(onHold(undefined)).toBeUndefined();
});
