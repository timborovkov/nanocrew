import { expect, test } from 'bun:test';

import { filledFrom, oneClick, slotsIn } from '@/lib/inquiries';
import type { InquiryField, Question } from '@/lib/types';

const about = { hint: null, required: true };
const choice: InquiryField = {
    ...about,
    name: 'approval_choice',
    label: 'Send this email?',
    kind: 'one',
    options: [
        { value: 'ALLOW_ONCE', label: 'Allow once' },
        { value: 'DENY_ONCE', label: 'Don’t allow' },
    ],
};

function asks(id: string, ...fields: InquiryField[]): Question {
    return {
        id,
        tool: 'gmail__send_message',
        arguments: {},
        reason: null,
        entry: null,
        outdated: false,
        lent: false,
        inquiry: [{ key: 'ask', message: '', fields }],
    };
}

test('one click answers a single choice, and nothing else', () => {
    expect(oneClick(slotsIn([asks('a', choice)]))?.options).toHaveLength(2);
    expect(oneClick(slotsIn([asks('a', choice), asks('b', choice)]))).toBeUndefined();
    expect(oneClick(slotsIn([asks('a')]))).toBeUndefined();

    const many = Array.from({ length: 7 }, (_, index) => ({
        value: `${index}`,
        label: `${index}`,
    }));
    expect(oneClick(slotsIn([asks('a', { ...choice, options: many })]))).toBeUndefined();
});

test('answers go back to the call and field they are for', () => {
    const slots = slotsIn([
        asks('a', choice),
        asks('b', choice, { ...about, name: 'loud', label: 'Loud', kind: 'yes_no' }),
    ]);
    const [first, second] = slots;
    const values = { [first?.id ?? '']: ['ALLOW_ONCE'], [second?.id ?? '']: ['DENY_ONCE'] };

    expect(filledFrom(slots, values)).toEqual([
        { call: 'a', form: 'ask', field: 'approval_choice', value: 'ALLOW_ONCE' },
        { call: 'b', form: 'ask', field: 'approval_choice', value: 'DENY_ONCE' },
        { call: 'b', form: 'ask', field: 'loud', value: 'false' },
    ]);
});
