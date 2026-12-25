import { expect, test } from 'bun:test';

import { newestAnswer } from '@/lib/listening';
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

    expect(newestAnswer({ entries })).toBe('1');
    expect(newestAnswer({ entries: [] })).toBeUndefined();
});
