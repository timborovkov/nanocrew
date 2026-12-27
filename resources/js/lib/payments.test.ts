import { expect, test } from 'bun:test';

import { endsWith, howItWent, whoMayPay } from '@/lib/payments';

test('a card shows its brand and its last digits', () => {
    expect(endsWith({ brand: 'Visa', last_four: '4242' })).toBe('Visa •••• 4242');
});

test('every payment asks, whoever may make it', () => {
    const nanos = [{ id: 1, name: 'Ada' }] as Parameters<typeof whoMayPay>[1];

    expect(whoMayPay({ all_nanos: true, nano_ids: [] }, nanos)).toBe(
        'For all your nanos, you say yes each time',
    );
    expect(whoMayPay({ all_nanos: false, nano_ids: [1] }, nanos)).toBe(
        'For Ada, you say yes each time',
    );
    expect(whoMayPay({ all_nanos: false, nano_ids: [] }, nanos)).toBe('No nano may use it yet');
});

test('a payment that was cut off isn’t said to have failed', () => {
    expect(howItWent({ status: 'began' })).toBe('nobody knows whether it was paid');
});
