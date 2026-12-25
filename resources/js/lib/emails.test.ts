import { expect, test } from 'bun:test';

import { emailOf } from '@/lib/emails';

import cases from '../../../tests/fixtures/emails.json';

test('tells an email from other calls', () => {
    expect(cases.length).toBeGreaterThan(5);

    for (const { it, tool, arguments: input, email } of cases) {
        expect({ it, email: emailOf(tool, input) ?? null }).toEqual({ it, email: email as never });
    }
});
