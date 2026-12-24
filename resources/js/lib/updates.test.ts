import { expect, test } from 'bun:test';

import { isDue } from '@/lib/updates';

test('a page loads a new version by itself once a minute at most', () => {
    expect(isDue(1_000_000, null)).toBe(true);
    expect(isDue(1_000_000, '990000')).toBe(false);
    expect(isDue(1_000_000, '900000')).toBe(true);
});
