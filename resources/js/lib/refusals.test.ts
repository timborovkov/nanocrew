import { expect, test } from 'bun:test';

import { refusal } from '@/lib/refusals';

test('only a refusal has errors for the form', () => {
    expect(
        refusal({ status: 422, data: { errors: { text: ['Memory is full.', 'No.'] } } }),
    ).toEqual({
        text: 'Memory is full.',
    });
    expect(refusal({ status: 422, data: '<h1>Unprocessable</h1>' })).toBeNull();
    expect(refusal({ status: 409, data: '<h1>Conflict</h1>' })).toBeNull();
});
