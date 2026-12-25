import { expect, test } from 'bun:test';

import { channelStatus, mailWaits } from '@/lib/channels';

test('a row says how far it is, and first whether it needs someone', () => {
    const row = { isSetUp: false, isLinked: false, needsYou: false };

    expect(channelStatus(row)).toBe('Not set up');
    expect(channelStatus({ ...row, isSetUp: true })).toBe('Not linked');
    expect(channelStatus({ ...row, isSetUp: true, isLinked: true })).toBe('Linked');
    expect(channelStatus({ isSetUp: true, isLinked: true, needsYou: true })).toBe('Needs you');
});

test('mail that didn’t get through opens the row', () => {
    const account = { waiting: [], lost: [], problem: null };

    expect(mailWaits(null)).toBe(false);
    expect(mailWaits(account)).toBe(false);
    expect(mailWaits({ ...account, lost: ['Too big.'] })).toBe(true);
    expect(mailWaits({ ...account, problem: 'Not signed.' })).toBe(true);
});
