import { expect, test } from 'bun:test';

import { guestLinkIn, tokenIn } from '@/lib/invites';

test('finds the token of an invite link', () => {
    const token = 'aB3'.repeat(14);

    expect(tokenIn(`#${token}`)).toBe(token);
    expect(tokenIn('')).toBeNull();
    expect(tokenIn('#main')).toBeNull();
    expect(tokenIn('#<script>alert(1)</script>')).toBeNull();
});

test('a guest’s app only takes a link for guests of its own site', () => {
    const here = 'https://nanocrew.test';
    const rest = `/guest/5/join#${'aB3'.repeat(14)}`;

    expect(guestLinkIn(` ${here}${rest}\n`, here)).toBe(rest);

    for (const text of [
        '',
        rest,
        `https://elsewhere.test${rest}`,
        `${here}/guest/5/join`,
        `${here}/guest/5#${'aB3'.repeat(14)}`,
        `${here}/invite#${'aB3'.repeat(14)}`,
        'javascript:alert(1)',
    ]) {
        expect(guestLinkIn(text, here)).toBeUndefined();
    }
});
