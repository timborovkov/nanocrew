import { expect, test } from 'bun:test';

import { editsFrom, mayEdit, textsIn, yesTo } from '@/lib/edits';
import type { Question } from '@/lib/types';

const mail: Question = {
    id: 'a',
    tool: 'answer_mail',
    arguments: { id: 3, to: 'bo@example.com', text: 'We open at nine.\u200b' },
    editable: ['text'],
    reason: null,
    entry: null,
    outdated: false,
    lent: false,
};
const command: Question = {
    ...mail,
    id: 'b',
    tool: 'run_command',
    arguments: { command: 'ls' },
    editable: [],
};

test('offers only the texts that may change', () => {
    expect(mayEdit([command])).toBe(false);
    expect(mayEdit([command, mail])).toBe(true);
    expect(textsIn([command, mail])).toEqual([
        {
            call: 'a',
            field: 'text',
            label: 'Answer to bo@example.com',
            text: 'We open at nine.',
            hadHidden: true,
        },
    ]);
});

test('sends just what someone could see, with its spaces', () => {
    const [text] = textsIn([mail]);

    expect(text && editsFrom([{ ...text, text: ' At\u202e ten.\n' }])).toEqual([
        { call: 'a', field: 'text', text: ' At ten.\n' },
    ]);
});

test('says what the button does', () => {
    expect(yesTo([mail])).toBe('Send');
    expect(yesTo([mail, command])).toBe('Allow with changes');
});
