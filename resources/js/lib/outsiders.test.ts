import { expect, test } from 'bun:test';

import { isForGuests, isForOutsiders } from '@/lib/outsiders';

test('knows the pages of people without an account', () => {
    expect(isForOutsiders('/p/abc')).toBe(true);
    expect(isForOutsiders('/guest/1/join')).toBe(true);
    expect(isForOutsiders('/pages/1')).toBe(false);
    expect(isForOutsiders('/guests/1')).toBe(false);
    expect(isForGuests('/p/abc')).toBe(false);
});
