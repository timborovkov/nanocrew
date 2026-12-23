import { expect, test } from 'bun:test';

import { tokenIn } from '@/lib/invites';

test('finds the token of an invite link', () => {
    const token = 'aB3'.repeat(14);

    expect(tokenIn(`#${token}`)).toBe(token);
    expect(tokenIn('')).toBeNull();
    expect(tokenIn('#main')).toBeNull();
    expect(tokenIn('#<script>alert(1)</script>')).toBeNull();
});
