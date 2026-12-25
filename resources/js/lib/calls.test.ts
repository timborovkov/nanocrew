import { describe, expect, test } from 'bun:test';

import { callStatus, numbered, speakerOf } from '@/lib/calls';
import { describeTool } from '@/lib/tools';
import type { PhoneCall } from '@/lib/types';

const CALL: PhoneCall = {
    id: 1,
    who: 'Trattoria Rossi',
    number: '+4930222222',
    status: 'ringing',
    question: null,
    said: [
        { speaker: 'nano', text: 'Hello' },
        { speaker: 'them', text: 'Hello?' },
    ],
    answered_at: null,
};

describe('a call', () => {
    test('says how far it is', () => {
        expect(callStatus(CALL)).toBe('Ringing');
        expect(callStatus({ ...CALL, status: 'talking' })).toBe('Talking');
        expect(callStatus({ ...CALL, status: 'on_hold' })).toBe('On hold. Nobody there hears it');
    });

    test('says who spoke', () => {
        const lines = numbered(CALL.said);

        expect(lines.map(({ id }) => id)).toEqual([0, 1]);
        expect(lines.map((line) => speakerOf(line, 'Crumb', CALL.who))).toEqual([
            'Crumb',
            'Trattoria Rossi',
        ]);
        expect(speakerOf({ speaker: 'note', text: '' }, 'Crumb', CALL.who)).toBe('');
    });

    test('shows all it may say before someone allows it', () => {
        const use = (maySay: unknown) =>
            describeTool({
                key: 'a',
                run_id: null,
                failed: false,
                denied: false,
                id: 'a',
                tool: 'place_call',
                arguments: {
                    number: '+49 30 222222',
                    who: 'Trattoria Rossi',
                    goal: 'Book a table',
                    may_say: maySay,
                },
                output: null,
            });

        expect(use(['Name: Ada', 'Four people']).input).toBe(
            '+49 30 222222\n\nBook a table\n\nWhat it may say about you:\n- Name: Ada\n- Four people',
        );
        expect(use([]).input).toContain('nothing about you besides your name');
        expect(use([]).title).toBe('Call Trattoria Rossi');
    });
});
