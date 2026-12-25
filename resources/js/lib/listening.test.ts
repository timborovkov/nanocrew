import { expect, test } from 'bun:test';

import { newAnswers, newestAnswer } from '@/lib/listening';
import type { Entry } from '@/lib/types';

const said = (key: string, more: object) =>
    ({ kind: 'said', key, by: 'assistant', text: 'Hi', at: 'now', ...more }) as unknown as Entry;

test('the newest answer is the last thing a nano said to people', () => {
    const entries = [
        said('1', {}),
        said('2', { by: 'user' }),
        said('3', { text: '' }),
        said('4', { exchange_id: 5 }),
        said('5', { at: undefined }),
    ];

    expect(newestAnswer(entries)).toBe('1');
    expect(newestAnswer([])).toBeUndefined();
});

test('each finished answer is new, and what was said on the way is not', () => {
    const entries = [
        said('1', { by: 'user' }),
        said('2', {}),
        said('3', { by: 'user' }),
        said('4', { text: 'I’ll look that up.' }),
        said('5', {}),
        said('6', { by: 'user' }),
        said('7', {}),
    ];

    expect(newAnswers({ entries, working: true }, '2')).toEqual(['5']);
    expect(newAnswers({ entries, working: false }, '2')).toEqual(['5', '7']);
    expect(newAnswers({ entries, working: false }, '7')).toEqual([]);
    expect(newAnswers({ entries, working: false }, undefined)).toEqual(['2', '5', '7']);

    // What they knew isn't there any more...
    expect(newAnswers({ entries, working: true }, '0')).toEqual([]);
    expect(newAnswers({ entries, working: false }, '0')).toEqual(['7']);
});
