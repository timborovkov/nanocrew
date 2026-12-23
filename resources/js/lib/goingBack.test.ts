import { expect, test } from 'bun:test';

import { isForSomeoneElse } from '@/lib/goingBack';

const entry = (userId?: number | null) => ({
    page: { props: userId === undefined ? {} : { userId } },
});

test('an entry only counts for whoever it was made for', () => {
    expect(isForSomeoneElse(entry(1), '1')).toBe(false);
    expect(isForSomeoneElse(entry(1), '2')).toBe(true);
    // They logged out, or it isn't known who is here...
    expect(isForSomeoneElse(entry(1), '')).toBe(true);
    expect(isForSomeoneElse(entry(1), null)).toBe(true);
    // The login page, for someone who is in by now...
    expect(isForSomeoneElse(entry(null), '1')).toBe(true);
    expect(isForSomeoneElse(entry(null), '')).toBe(false);
});

test('what belongs to nobody, or is encrypted, stays', () => {
    expect(isForSomeoneElse(entry(), '1')).toBe(false);
    expect(isForSomeoneElse(null, '1')).toBe(false);
    expect(isForSomeoneElse({}, '1')).toBe(false);
    expect(isForSomeoneElse({ page: new ArrayBuffer(8) }, '1')).toBe(false);
});
