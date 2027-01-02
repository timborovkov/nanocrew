import { describe, expect, test } from 'bun:test';

import { hasEdge, inGrids } from '@/lib/layouts';
import type { Part } from '@/lib/layouts';

const text = (words: string): Part => ({ component: 'Text', text: words, variant: null });
const card = (child: Part): Part => ({ component: 'Card', child });

describe('inGrids', () => {
    test('puts cards that follow each other side by side', () => {
        const a = card(text('a'));
        const b = card(text('b'));
        const c = card(text('c'));

        expect(inGrids([text('Two'), a, b, text('One'), c])).toEqual([
            text('Two'),
            { component: 'Row', children: [a, b] },
            text('One'),
            c,
        ]);
        expect(inGrids([])).toEqual([]);
    });
});

describe('hasEdge', () => {
    test('finds what has a box of its own, however deep it is', () => {
        const figures: Part = { component: 'Figures', title: null, figures: [] };

        expect(hasEdge(text('a'))).toBe(false);
        expect(hasEdge({ component: 'Column', children: [text('a'), figures] })).toBe(true);
        expect(hasEdge({ component: 'Tabs', tabs: [{ title: 'a', child: figures }] })).toBe(true);
        expect(hasEdge(card(text('a')))).toBe(true);
    });
});
