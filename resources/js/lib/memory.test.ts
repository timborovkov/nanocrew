import { expect, test } from 'bun:test';

import { listMemories, searchMemories } from '@/lib/memory';
import type { Memory } from '@/lib/types';

const memory = (id: number, text: string): Memory => ({
    id,
    text,
    by_owner: false,
    unchecked: false,
    writer: null,
    author_id: null,
    updated_at: `2026-01-0${id}T10:00:00Z`,
});

test('a search needs every word, and the newest comes first', () => {
    const memories = [
        memory(1, 'Likes oats'),
        memory(2, 'Likes rye'),
        memory(3, 'Oats on Fridays'),
    ];
    const ids = (query: string) => searchMemories(memories, query).map(({ id }) => id);

    expect(ids('')).toEqual([3, 2, 1]);
    expect(ids(' OATS ')).toEqual([3, 1]);
    expect(ids('oats likes')).toEqual([1]);
});

test('an entry being edited stays listed, whatever they search for and even if it was deleted', () => {
    const [oats, rye, gone] = [memory(1, 'Oats'), memory(2, 'Rye'), memory(3, 'Barley')];
    const items = listMemories([oats, { ...rye, text: 'Spelt' }], 'oats', [rye, gone]);

    expect(items.map(({ memory, gone }) => [memory.text, gone])).toEqual([
        ['Barley', true],
        ['Spelt', false],
        ['Oats', false],
    ]);
});
