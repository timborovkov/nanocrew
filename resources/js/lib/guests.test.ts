import { expect, test } from 'bun:test';

import { leftOf } from '@/lib/guests';
import type { GuestLink } from '@/lib/guests';

const LINK: GuestLink = {
    id: 1,
    inviter: 'Ann',
    by_guest: false,
    role: 'viewer',
    created_at: '2027-02-01T10:00:00Z',
    expires_at: null,
    most_uses: null,
    uses: 3,
};

test('a link says how much is left of it', () => {
    expect(leftOf(LINK)).toBe('3 joined');
    expect(leftOf({ ...LINK, most_uses: 5 })).toBe('For 2 more people');
    expect(leftOf({ ...LINK, most_uses: 4, expires_at: '2027-02-08T10:00:00Z' })).toStartWith(
        'For one more person, until ',
    );
});
