import { describe, expect, test } from 'bun:test';

import { isAlike, keepSame } from '@/lib/same';

const copy = <T>(value: T): T => structuredClone(value);

describe('keepSame', () => {
    const chat = {
        entries: [
            { key: '1-text', text: 'Hello', files: [{ id: 1, name: 'a.txt' }] },
            { key: '2-text', text: 'Hi', files: [] },
        ],
        runs: { 7: { status: 'running', worked_ms: 0 } },
        error: null,
    };

    test('gives back what was there when nothing changed', () => {
        expect(keepSame(chat, copy(chat))).toBe(chat);
    });

    test('only changes what changed, and all it is part of', () => {
        const next = copy(chat);
        next.runs[7].status = 'completed';
        const kept = keepSame(chat, next);

        expect(kept).toEqual(next);
        expect(kept).not.toBe(chat);
        expect(kept.entries).toBe(chat.entries);
        expect(kept.runs).not.toBe(chat.runs);
    });

    test('finds messages that moved up because the oldest left', () => {
        const next = copy(chat);
        next.entries = [next.entries[1]!, { key: '3-text', text: 'New', files: [] }];
        const kept = keepSame(chat, next);

        expect(kept).toEqual(next);
        expect(kept.entries[0]).toBe(chat.entries[1]);
    });

    test('takes over what is new, gone or of another kind', () => {
        for (const [before, next] of [
            [{ a: 1 }, { a: 1, b: undefined }],
            [{ a: 1, b: 2 }, { a: 1 }],
            [{ a: undefined }, { b: undefined }],
            [[1, 2], [1]],
            [[1], { 0: 1 }],
            [null, {}],
            [{}, null],
            [undefined, [1]],
            [{ id: 1 }, { id: 2 }],
        ]) {
            expect(keepSame(before, next)).toStrictEqual(next as never);
        }
    });

    test('never mixes up items that share a name', () => {
        const next = [
            { id: 1, text: 'c' },
            { id: 1, text: 'b' },
        ];

        expect(
            keepSame(
                [
                    { id: 1, text: 'a' },
                    { id: 1, text: 'b' },
                ],
                next,
            ),
        ).toEqual(next);
    });

    test('keeps a field with a name that means something to JavaScript', () => {
        const next = JSON.parse('{"__proto__": {"a": 2}, "b": 1}') as object;
        const kept = keepSame(JSON.parse('{"__proto__": {"a": 1}, "b": 1}'), next);

        expect(JSON.stringify(kept)).toBe(JSON.stringify(next));
        expect(Object.getPrototypeOf(kept)).toBe(Object.prototype);
    });
});

describe('isAlike', () => {
    const entry = { text: 'Hello' };

    test('looks at each field, and no deeper', () => {
        expect(isAlike({ key: 'a', entry }, { key: 'a', entry })).toBe(true);
        expect(isAlike({ key: 'a', entry }, { key: 'a', entry: { ...entry } })).toBe(false);
        expect(isAlike({ a: undefined }, { b: undefined })).toBe(false);
        expect(isAlike({ a: 1 }, { a: 1, b: 2 })).toBe(false);
        expect(isAlike(undefined, {})).toBe(false);
    });

    test('looks at each place of a list', () => {
        expect(isAlike([entry], [entry])).toBe(true);
        expect(isAlike([entry], [entry, entry])).toBe(false);
        expect(isAlike([entry], [{ ...entry }])).toBe(false);
    });
});
