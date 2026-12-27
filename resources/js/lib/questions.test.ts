import { expect, test } from 'bun:test';

import { askedQuestion, howItStands, withClick } from '@/lib/questions';
import type { ToolUse } from '@/lib/types';

const use = (more: Partial<ToolUse> = {}): ToolUse => ({
    key: '1',
    id: '1',
    tool: 'ask_question',
    run_id: 1,
    arguments: {
        question: 'Which one?',
        options: [{ label: 'Red', explanation: 'Like the\nlogo' }, { label: 'Blue\u200B' }],
    },
    output: { kind: 'json', value: { question: 7 } },
    failed: false,
    denied: false,
    ...more,
});

test('askedQuestion shows what was asked, with nothing hidden in it', () => {
    expect(askedQuestion(use())).toEqual({
        id: 7,
        text: 'Which one?',
        options: [
            { label: 'Red', about: 'Like the logo' },
            { label: 'Blue⟨U+200B⟩', about: '' },
        ],
        status: 'open',
        picked: null,
    });

    const answered = askedQuestion(use({ question: { id: 7, status: 'answered', picked: 1 } }));
    expect(answered?.status).toBe('answered');
    expect(answered?.picked).toBe(1);
});

test('only a call that asked something is a question', () => {
    expect(askedQuestion(use({ output: null }))).toBeUndefined();
    expect(askedQuestion(use({ failed: true }))).toBeUndefined();
    expect(askedQuestion(use({ tool: 'offer_app' }))).toBeUndefined();
    // Others don't get to see what it was...
    expect(askedQuestion(use({ arguments: {} }))).toBeUndefined();
    // What a nano needs its owner for while it keeps at something, without options...
    expect(
        askedQuestion(
            use({ tool: 'ask_owner', output: { kind: 'json', value: { note: 'Ask them.' } } }),
        ),
    ).toBeUndefined();
});

test('a click shows at once, but not over what the server says', () => {
    const open = askedQuestion(use())!;

    expect(howItStands(open)).toBe('Pick one, or write your own answer.');
    expect(howItStands(withClick(open, undefined))).toBe('Pick one, or write your own answer.');
    expect(howItStands(withClick(open, 0))).toBe('You picked “Red”.');
    expect(howItStands(withClick({ ...open, status: 'passed_over' }, 0))).toBe(
        'You wrote something else.',
    );
    expect(howItStands({ ...open, status: 'replaced' })).toBe('A newer question took its place.');
});
