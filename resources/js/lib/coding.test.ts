import { expect, test } from 'bun:test';

import { startsFrom } from '@/lib/coding';

test('it says what work starts from', () => {
    expect(startsFrom({ repository: 'mara/shop', branch: null })).toBe('mara/shop');
    expect(startsFrom({ repository: 'mara/shop', branch: 'next' })).toBe('mara/shop, from next');
    expect(startsFrom({ repository: 'mara/shop', branch: null, session: 'the cart' })).toBe(
        'mara/shop: the cart',
    );
});
