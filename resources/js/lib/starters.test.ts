import { expect, test } from 'bun:test';

import { STARTERS, switchStarter } from '@/lib/starters';

test('changing the starting point keeps what they wrote themselves', () => {
    const [blank, notes, editor] = STARTERS as [
        (typeof STARTERS)[0],
        (typeof STARTERS)[0],
        (typeof STARTERS)[0],
    ];

    expect(switchStarter(blank, blank, notes)).toEqual(notes);
    expect(switchStarter({ ...notes, name: 'Mo', glyph: 3 }, notes, editor)).toEqual({
        ...editor,
        name: 'Mo',
        color: notes.color,
        glyph: 3,
        picture: notes.picture,
    });
});
