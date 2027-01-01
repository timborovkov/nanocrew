import { expect, test } from 'bun:test';

import {
    bareOf,
    cellAt,
    findWords,
    nameOf,
    newIn,
    readDraft,
    keepDraft,
    readPicked,
    threadsOf,
    wordsSpot,
} from '@/lib/comments';
import type { Comment, Spot } from '@/lib/comments';

const comment = (id: number, more: Partial<Comment> = {}): Comment => ({
    id,
    parent: null,
    revision: 1,
    spot: null,
    text: 'Hm',
    person: 'Ann',
    nano: null,
    guest: null,
    at: '2027-01-01T00:00:00Z',
    is_new: false,
    is_done: false,
    may_delete: true,
    ...more,
});

const words = (quote: string, before = '', after = ''): Extract<Spot, { kind: 'words' }> => ({
    kind: 'words',
    quote,
    before,
    after,
});

function found(text: string, spot: Extract<Spot, { kind: 'words' }>): string | undefined {
    const place = findWords(bareOf(text), spot);

    return place && `${text.slice(0, place.start)}[${text.slice(place.start, place.end)}]`;
}

test('answers belong to what they answer', () => {
    const threads = threadsOf([
        comment(1),
        comment(2, { is_new: true }),
        comment(3, { parent: 1, is_new: true }),
        comment(4, { is_new: true, is_done: true }),
    ]);

    expect(threads.map(({ comment: { id }, answers }) => [id, answers.length])).toEqual([
        [1, 1],
        [2, 0],
        [4, 0],
    ]);
    expect(newIn(threads)).toBe(2);
});

test('words are found again, whatever spaces are between them', () => {
    expect(found('Buy oatsand milk.', words('oats\n\nand'))).toBe('Buy [oatsand]');
    expect(found('Buy  oats\n and milk', words('oats and'))).toBe('Buy  [oats\n and]');
    expect(found('Buy oats.', words('rye'))).toBeUndefined();
    expect(found('Buy oats.', words(' '))).toBeUndefined();
});

test('what is around them says which of the same words it is', () => {
    const text = 'Tea is hot. Tea is cold. Tea is gone.';

    expect(found(text, words('Tea is', 'hot. ', ' cold'))).toBe('Tea is hot. [Tea is]');
    expect(found(text, words('Tea is', 'cold. ', ' gone'))).toBe(
        'Tea is hot. Tea is cold. [Tea is]',
    );
    // What was before it changed since...
    expect(found(text, words('Tea is', 'Milk. ', ' gone'))).toBe(
        'Tea is hot. Tea is cold. [Tea is]',
    );
});

test('only words that someone could have picked come out of a frame', () => {
    expect(readPicked({ quote: ' Oats ', before: 'x'.repeat(100), after: '' })).toEqual(
        words('Oats', 'x'.repeat(60)),
    );

    for (const wrong of [null, 'Oats', {}, { quote: 1 }, { quote: ' ', before: '', after: '' }]) {
        expect(readPicked(wrong)).toBeUndefined();
    }

    const long = wordsSpot(`${'x'.repeat(999)}😀`, '', '');
    expect(long?.kind === 'words' && long.quote.isWellFormed()).toBe(true);
});

test('a comment says what it is about', () => {
    expect(nameOf(words('Oats\n and milk'))).toBe('Oats and milk');
    expect(nameOf(words('a\u202Eb'))).toContain('U+202E');
    expect(nameOf({ kind: 'cell', sheet: 'Costs', cell: 'AB12' })).toBe('AB12 in Costs');
    expect(cellAt('AB12')).toEqual({ row: 11, column: 27 });
});

test('what someone began to write is still there later', () => {
    const draft = { ...readDraft(7), text: 'Rather rye' };
    keepDraft(draft, 7);

    expect(readDraft(7)).toEqual(draft);
    expect(readDraft(7, 1).text).toBe('');
    keepDraft({ ...draft, text: '' }, 7);
    expect(readDraft(7).text).toBe('');
});
