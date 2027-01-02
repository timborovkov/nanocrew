import { afterEach, beforeEach, describe, expect, test } from 'bun:test';

import {
    keepPullDraft,
    linesAt,
    moreLines,
    nameOfLines,
    NOTHING,
    placed,
    readPullDraft,
    readyToSend,
    rowsOf,
    rowsTo,
} from '@/lib/pull-comments';
import { changedLinesOf } from '@/lib/pulls';
import type { Changes } from '@/lib/types';

const PATCH = [
    '@@ -1,3 +1,4 @@',
    ' one',
    '-two',
    '+zwei',
    '+drei',
    ' four',
    '@@ -20,2 +21,2 @@',
    '-old',
    '+new',
].join('\n');
const lines = changedLinesOf(PATCH);

const changes = (head: string, patch: string | null): Extract<Changes, { kind: 'files' }> => ({
    kind: 'files',
    head,
    left_out: 0,
    files: [
        {
            path: 'a.ts',
            before: null,
            status: 'modified',
            additions: 1,
            deletions: 1,
            lines: patch,
            is_big: false,
            address: 'https://github.com/mara/shop/pull/12/files',
        },
    ],
});

describe('picking lines', () => {
    test('lines after the change and removed ones have numbers of their own', () => {
        expect(linesAt('a.ts', 'c1', lines, { from: 1, to: 3 })).toEqual({
            path: 'a.ts',
            commit: 'c1',
            lines: [2, 3],
            removed: [2, 2],
            code: '-two\n+zwei\n+drei',
        });
        expect(linesAt('a.ts', 'c1', lines, { from: 1, to: 1 })).toMatchObject({
            lines: null,
            removed: [2, 2],
        });
    });

    test('nothing goes across lines that are left out', () => {
        expect(lines[5]?.kind).toBe('gap');
        expect(rowsTo(lines, 3, 7)).toEqual({ from: 3, to: 4 });
        expect(rowsTo(lines, 7, 0)).toEqual({ from: 6, to: 7 });
        expect(rowsTo(lines, 3, 1)).toEqual({ from: 1, to: 3 });
    });

    test('how many more there are fits one too', () => {
        expect([moreLines(1), moreLines(3)]).toEqual(['1 more line', '3 more lines']);
    });

    test('they have a name', () => {
        expect(nameOfLines({ lines: [4, 4], removed: null })).toBe('line 4');
        expect(nameOfLines({ lines: [4, 6], removed: [2, 3] })).toBe(
            'lines 4–6 and removed lines 2–3',
        );
    });
});

describe('after a new commit', () => {
    const about = linesAt('a.ts', 'c1', lines, { from: 2, to: 3 });

    test('lines that moved get their new numbers', () => {
        const moved = changes(
            'c2',
            `@@ -1,3 +1,6 @@\n+x\n+y\n${PATCH.split('\n').slice(1).join('\n')}`,
        );

        expect(placed({ about }, moved)).toEqual({
            about: { ...about, commit: 'c2', lines: [4, 5] },
            rows: { from: 4, to: 5 },
        });
    });

    test('lines that are gone stay as they were', () => {
        expect(placed({ about }, changes('c2', '@@ -1 +1 @@\n-a\n+b'))).toEqual({ about });
        expect(placed({ about }, changes('c2', null))).toEqual({ about });
    });

    test('of the same lines, the nearest count', () => {
        const twice = changedLinesOf('@@ -1,0 +1,1 @@\n+same\n@@ -50,0 +51,1 @@\n+same');
        const second = linesAt('a.ts', 'c1', twice, { from: 2, to: 2 });

        expect(rowsOf(twice, second)).toEqual({ from: 2, to: 2 });
        expect(rowsOf(twice, { ...second, lines: [3, 3] })).toEqual({ from: 0, to: 0 });
    });
});

describe('what is not sent yet', () => {
    const kept = new Map<string, string>();

    beforeEach(() => {
        kept.clear();
        Object.defineProperty(globalThis, 'sessionStorage', {
            configurable: true,
            value: {
                getItem: (name: string) => kept.get(name) ?? null,
                setItem: (name: string, value: string) => kept.set(name, value),
                removeItem: (name: string) => kept.delete(name),
            },
        });
    });

    afterEach(() => {
        Reflect.deleteProperty(globalThis, 'sessionStorage');
    });

    test('is still there after a reload, and gone once it is sent', () => {
        const draft = { comments: [{ key: 'a', text: 'Why?' }], text: 'And' };
        keepPullDraft(1, draft);

        expect(readPullDraft(1)).toEqual(draft);
        expect(readPullDraft(2)).toBe(NOTHING);

        keepPullDraft(1, NOTHING);
        expect(kept.size).toBe(0);
    });

    test('goes along with what is in the field, and without comments that were emptied', () => {
        const about = linesAt('a.ts', 'c1', lines, { from: 1, to: 1 });
        const ready = readyToSend({
            comments: [
                { key: 'a', text: ' Why? ', about },
                { key: 'b', text: ' ', about },
            ],
            text: 'And this ',
            about,
        });

        expect(ready.comments.map(({ text }) => text)).toEqual(['Why?', 'And this']);
        expect(ready.comments[1]?.about).toEqual(about);
        expect(ready).not.toHaveProperty('about');
        expect(readyToSend({ comments: [], text: '', about })).toEqual({
            comments: [],
            text: '',
            about,
        });
    });
});
