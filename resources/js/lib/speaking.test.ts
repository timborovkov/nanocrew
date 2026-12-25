import { expect, test } from 'bun:test';

import { whyNotYet } from '@/lib/speaking';

test('words that wait say why', () => {
    const sending = { text: 'Hi', picks: [], mentions: [] };

    expect(whyNotYet({ preparing: 0 })).toBeUndefined();
    expect(whyNotYet({ preparing: 0, sending })).toContain('still on its way');
    expect(whyNotYet({ preparing: 1 })).toContain('files');
});
