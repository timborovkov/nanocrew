import { expect, test } from 'bun:test';

import { forgetDrafts } from '@/lib/drafts';
import { forgetNewNano, keepNewNano, readNewNano } from '@/lib/new-nano-draft';
import { STARTERS } from '@/lib/starters';

const [first] = STARTERS;
const begun = { profile: { ...first, name: 'Pip' }, starter: first };

test('a nano someone began to make is there until it is made', () => {
    keepNewNano(begun, first);
    expect(readNewNano()).toEqual(begun);

    forgetNewNano();
    expect(readNewNano()).toBeUndefined();
});

test('nothing is kept of an empty form', () => {
    keepNewNano(begun, first);
    keepNewNano({ profile: { ...first }, starter: first }, first);

    expect(readNewNano()).toBeUndefined();
});

test('nothing is left for the next person after logging out', () => {
    keepNewNano(begun, first);
    forgetDrafts();

    expect(readNewNano()).toBeUndefined();
});
