import { expect, test } from 'bun:test';

import { Children, isValidElement } from 'react';

import { Pieces } from '@/components/CodeText';

test('the pieces of a block come in one new element, or adding them freezes the page', () => {
    const pieces = Pieces({
        tokens: [
            { at: 0, text: 'let', kind: 'keyword' },
            { at: 3, text: ' a' },
        ],
    });

    expect(Children.count(pieces)).toBe(1);
    expect(isValidElement(pieces) && pieces.type).toBe('span');
});
