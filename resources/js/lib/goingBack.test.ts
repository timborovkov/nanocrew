import { expect, test } from 'bun:test';

import { isForSomeoneElse, isMixed, isNewHere, mayBeAnother } from '@/lib/goingBack';

const entry = (userId?: number | null) => ({
    page: { props: userId === undefined ? {} : { userId } },
});
const encrypted = { page: new ArrayBuffer(8) };

test('an entry only counts for whoever it was made for', () => {
    expect(isForSomeoneElse(entry(1), '1', '1')).toBe(false);
    expect(isForSomeoneElse(entry(1), '2', '2')).toBe(true);
    // They logged out, or it isn't known who is here...
    expect(isForSomeoneElse(entry(1), '1', '')).toBe(true);
    expect(isForSomeoneElse(entry(1), null, null)).toBe(true);
    // The login page, for someone who is in by now...
    expect(isForSomeoneElse(entry(null), '1', '1')).toBe(true);
    expect(isForSomeoneElse(entry(null), null, '')).toBe(false);
});

test('an encrypted entry goes by whose pages this tab had', () => {
    expect(isForSomeoneElse(encrypted, '1', '1')).toBe(false);
    // Someone logged out or in, in another tab...
    expect(isForSomeoneElse(encrypted, '1', '')).toBe(true);
    expect(isForSomeoneElse(encrypted, '1', '2')).toBe(true);
    expect(isForSomeoneElse(encrypted, null, '')).toBe(false);
    // Nothing may be kept...
    expect(isForSomeoneElse(encrypted, null, null)).toBe(false);
});

test('what belongs to nobody stays', () => {
    expect(isForSomeoneElse(entry(), '1', '2')).toBe(false);
    expect(isForSomeoneElse(null, '1', '2')).toBe(false);
    expect(isForSomeoneElse({}, '1', '2')).toBe(false);
});

test('an answer for someone else never joins the page on screen', () => {
    expect(isMixed('1', '2')).toBe(true);
    expect(isMixed('1', '1')).toBe(false);
    // Logging in and out brings a whole page...
    expect(isMixed('', '2')).toBe(false);
    expect(isMixed('1', '')).toBe(false);
    expect(isMixed(undefined, '2')).toBe(false);
});

test('a tab stays theirs while they are logged out', () => {
    expect(isNewHere('2', '1')).toBe(true);
    expect(isNewHere('1', '1')).toBe(false);
    expect(isNewHere('', '1')).toBe(false);
    expect(isNewHere('1', null)).toBe(false);
});

test('what was shared is only for whoever is still here', () => {
    expect(mayBeAnother('1', '1')).toBe(false);
    expect(mayBeAnother('1', null)).toBe(false);
    expect(mayBeAnother('2', '1')).toBe(true);
    // Signed out, so it can't be told who comes next...
    expect(mayBeAnother('', '1')).toBe(true);
    expect(mayBeAnother('', null)).toBe(true);
});
