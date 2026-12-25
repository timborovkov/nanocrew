import { expect, test } from 'bun:test';

import { noPassword, people } from '@/lib/sso';

test('one person is not one people', () => {
    expect([1, 2, 1200].map(people)).toEqual(['1 person', '2 people', '1,200 people']);
});

test('nobody without a password needs no warning', () => {
    expect(noPassword(0)).toBe('');
    expect(noPassword(1)).toStartWith('1 person here has no password');
    expect(noPassword(3)).toStartWith('3 people here have no password');
});
