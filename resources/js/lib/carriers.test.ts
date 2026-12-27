import { expect, test } from 'bun:test';

import { keepsToken, switchCarrier } from '@/lib/carriers';

test('a token is only kept for the account it is for', () => {
    const saved = { carrier: 'twilio', account: 'AC1' } as const;

    expect(keepsToken(saved, saved)).toBe(true);
    expect(keepsToken({ ...saved, account: 'AC2' }, saved)).toBe(false);
    expect(keepsToken({ ...saved, carrier: 'elks' }, saved)).toBe(false);
    expect(keepsToken(saved, null)).toBe(false);
    // The form never has this one...
    const telnyx = { carrier: 'telnyx', account: 'found-by-itself' } as const;
    expect(keepsToken({ carrier: 'telnyx', account: '' }, telnyx)).toBe(true);
});

test('another company starts without the keys of the last one', () => {
    expect(switchCarrier('elks')).toEqual({
        carrier: 'elks',
        account: '',
        token: '',
        public_key: '',
    });
});
