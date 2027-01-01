import { expect, test } from 'bun:test';

import { workOut, Wrong } from '@/lib/formulas';
import {
    asPasted,
    cellOf,
    columnName,
    draftAfter,
    linkIn,
    readBook,
    shownCell,
    asText,
    typedAs,
    withCell,
    withPasted,
} from '@/lib/sheets';
import type { Cell } from '@/lib/sheets';

const bookOf = (rows: Cell[][]) => ({ sheets: [{ name: 'Costs', rows }] });

test('columns are called what they are everywhere', () => {
    expect([0, 25, 26, 51, 53, 99].map(columnName)).toEqual(['A', 'Z', 'AA', 'AZ', 'BB', 'CV']);
});

test('what someone types is a number only if nothing gets lost', () => {
    const cases: [string, Cell][] = [
        ['', null],
        ['  ', null],
        ['3.50', 3.5],
        ['-2', -2],
        ['12%', 0.12],
        ['true', true],
        ['007', '007'],
        ['1234567890123456', '1234567890123456'],
        ['+358 40', '+358 40'],
        [' =1+1 ', '=1+1'],
        ["'=1+1", "'=1+1"],
        ['Tea', 'Tea'],
    ];

    expect(cases.map(([typed]) => [typed, cellOf(typed)])).toEqual(cases);

    for (const cell of [null, 3.5, true, '=A1', "'=1", '007']) {
        expect(cellOf(typedAs(cell))).toBe(cell);
    }
});

test('changing a cell makes room for it, and what is empty at the end goes', () => {
    const book = bookOf([['What'], ['Tea', 3]]);
    const wider = withCell(book, { sheet: 0, row: 3, column: 2 }, 'x');

    expect(wider).toEqual(bookOf([['What'], ['Tea', 3], [], [null, null, 'x']]));
    expect(withCell(wider, { sheet: 0, row: 3, column: 2 }, null)).toEqual(book);
    expect(withCell(book, { sheet: 0, row: 0, column: 0 }, null).sheets[0]?.rows).toEqual([
        [],
        ['Tea', 3],
    ]);
    expect(book).toEqual(bookOf([['What'], ['Tea', 3]]));
});

test('a cell shows what it comes to', () => {
    expect(shownCell(0.125, 'percent')).toBe('12.5%');
    expect(shownCell(1234.567, 'number')).toBe('1,234.57');
    expect(shownCell(1234.5, 'money EUR')).toBe('€1,234.50');
    expect(shownCell('Tea', 'money EUR')).toBe('Tea');
    expect(shownCell(true)).toBe('TRUE');
    expect(shownCell(new Wrong('#REF!'), 'number')).toBe('#REF!');
    expect(shownCell('a\u202Eb')).toContain('U+202E');
});

test('only an address by itself is a link', () => {
    expect(linkIn('https://a.test/b')).toBe('https://a.test/b');
    expect([linkIn('see https://a.test'), linkIn('javascript:alert(1)'), linkIn(1)]).toEqual([
        undefined,
        undefined,
        undefined,
    ]);
});

test('nothing runs where a sheet is pasted', () => {
    const [values = []] = workOut(bookOf([['a\tb', "'=1+1", '-x', -3, '=1+1', null]]));

    expect(asPasted(values)).toBe("a b\t'=1+1\t'-x\t-3\t2\t");
});

test('several cells are pasted at once', () => {
    const at = { sheet: 0, row: 1, column: 1 };

    expect(withPasted(bookOf([['What']]), at, '1\t2\r\nx\t=B2\r\n')).toEqual(
        bookOf([['What'], [null, 1, 2], [null, 'x', '=B2']]),
    );
});

test('all of it is copied with what its formulas come to', () => {
    const [one] = bookOf([['Tea', '=1+1']]).sheets;

    expect(asText({ sheets: one ? [one] : [] })).toBe('Tea\t2');
    expect(asText({ sheets: one ? [one, { name: 'B', rows: [[1]] }] : [] })).toBe(
        'Costs\nTea\t2\n\nB\n1',
    );
});

test('a source that is no spreadsheet shows nothing', () => {
    expect([readBook('null'), readBook('{'), readBook('{"sheets":1}')]).toEqual(
        Array.from({ length: 3 }, () => ({ sheets: [] })),
    );
});

test('a cell with a line break in it is pasted as one', () => {
    const at = { sheet: 0, row: 0, column: 0 };

    expect(withPasted(bookOf([]), at, '"Tea\nand ""milk"""\t2\n5" pipe\t"x\n')).toEqual(
        bookOf([
            ['Tea\nand "milk"', 2],
            ['5" pipe', '"x'],
        ]),
    );
    expect(withPasted(bookOf([['a', 'b', 'c']]), at, '\t')).toEqual(bookOf([[null, null, 'c']]));
});

test('pasting a lot takes no time', () => {
    const text = Array.from({ length: 5000 }, (_, row) => `${row}\ta\tb\tc`).join('\n');
    const start = performance.now();
    const { sheets } = withPasted(bookOf([]), { sheet: 0, row: 0, column: 0 }, text);

    expect(sheets[0]?.rows).toHaveLength(5000);
    expect(performance.now() - start).toBeLessThan(1000);
});

test('what someone changes while a save takes is still there after it', () => {
    const sent = { revision: 2, book: bookOf([['Tea']]) };
    const later = { revision: 2, book: bookOf([['Coffee']]) };

    expect(draftAfter(sent, sent)).toBeUndefined();
    expect(draftAfter(sent, undefined)).toBeUndefined();
    expect(draftAfter(sent, later)).toEqual({ revision: 3, book: later.book });
});
