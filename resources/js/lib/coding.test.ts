import { expect, test } from 'bun:test';

import { startsFrom } from '@/lib/coding';

test('it says who works, and what that starts from', () => {
    const shop = { agent: 'claude', repository: 'mara/shop', branch: null } as const;

    expect(startsFrom(shop)).toBe('Claude Code, in mara/shop');
    expect(startsFrom({ ...shop, agent: 'codex', branch: 'next' })).toBe(
        'Codex, in mara/shop, from next',
    );
    expect(startsFrom({ ...shop, session: 'the cart' })).toBe(
        'Claude Code, in mara/shop: the cart',
    );
});
