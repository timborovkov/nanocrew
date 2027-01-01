import { expect, test } from 'bun:test';
import { readFileSync } from 'node:fs';
import { join } from 'node:path';

import { FUNCTION_NAMES, toText, workOut, Wrong } from '@/lib/formulas';
import type { Cell } from '@/lib/sheets';

/** What a formula comes to beside a few cells, as text. */
function comesTo(formula: string, rows: Cell[][] = COSTS): string {
    const book = {
        sheets: [
            { name: 'Costs', rows },
            { name: 'My sums', rows: [[formula, 7]] },
        ],
    };

    return toText(workOut(book)[1]?.[0]?.[0] ?? null);
}

const COSTS: Cell[][] = [
    ['What', 'Price', 'Paid'],
    ['Tea', 3.5, true],
    ['Oats', 2, false],
    ['tea towel', 10, true],
    ['Gift', null, null],
];

test('the server knows the same functions', () => {
    const source = readFileSync(join(import.meta.dir, '../../../src/actions/sheets.rs'), 'utf8');
    const [, list = ''] = /FUNCTIONS: &\[&str\] = &\[([^\]]*)\]/.exec(source) ?? [];
    const names = [...list.matchAll(/"([A-Z]+)"/g)].map(([, name]) => name);

    expect(names).toEqual(FUNCTION_NAMES);
});

test('a formula comes to what it does in other spreadsheets', () => {
    const cases: [string, string][] = [
        ['=1+2*3', '7'],
        ['=(1+2)*3', '9'],
        ['=2^3^2', '64'],
        ['=-2^2', '4'],
        ['=10-3-2', '5'],
        ['=50%', '0.5'],
        ['=0.1+0.2', '0.3'],
        ['="a"&1&TRUE', 'a1TRUE'],
        ['="say ""hi"""', 'say "hi"'],
        ['=1<>2', 'TRUE'],
        ['="A"="a"', 'TRUE'],
        ['=B1', '7'],
        ['=Costs!B2', '3.5'],
        ["='costs'!$B$2*2", '7'],
        ['=SUM(Costs!B2:B5)', '15.5'],
        ['=sum(Costs!B:B, 1)', '16.5'],
        ['=AVERAGE(Costs!B2:B4)', String(Number((15.5 / 3).toPrecision(15)))],
        ['=MEDIAN(Costs!B2:B4)', '3.5'],
        ['=MIN(Costs!B2:B4)&"-"&MAX(Costs!B2:B4)', '2-10'],
        ['=COUNT(Costs!A1:C5)&"/"&COUNTA(Costs!A1:C5)', '3/13'],
        ['=COUNTIF(Costs!A2:A5,"tea*")', '2'],
        ['=COUNTIF(Costs!B2:B5,">=3.5")', '2'],
        ['=COUNTIF(Costs!A2:A5,"<>Tea")', '3'],
        ['=SUMIF(Costs!A2:A5,"tea",Costs!B2:B5)', '3.5'],
        ['=SUMIF(Costs!B2:B5,">2")', '13.5'],
        ['=AVERAGEIF(Costs!C2:C5,TRUE,Costs!B2:B5)', '6.75'],
        ['=SUMPRODUCT(Costs!B2:B4,Costs!B2:B4)', '116.25'],
        ['=IF(Costs!B2>3;"dear";"cheap")', 'dear'],
        ['=IF(FALSE,1/0,5)', '5'],
        ['=IFERROR(1/0,"none")', 'none'],
        ['=AND(TRUE,1)&OR(FALSE,0)&NOT(TRUE)', 'TRUEFALSEFALSE'],
        ['=ROUND(1.005,2)&" "&ROUND(-2.5,0)&" "&ROUND(1234,-2)', '1.01 -3 1200'],
        ['=ROUNDUP(1.21,1)&" "&ROUNDDOWN(-1.29,1)', '1.3 -1.2'],
        ['=MOD(-3,5)', '2'],
        ['=LEN(TRIM("  a  b "))&UPPER("x")&LOWER("Y")', '3Xy'],
        ['=CONCATENATE("a",1,TRUE)', 'a1TRUE'],
        ['=SUM(Costs!A2,Costs!B2)&ABS(Costs!B3)&LEN(Costs!A2)', '3.523'],
        ['=COUNTIF(Costs!A2:A5,Costs!A2)', '1'],
        ['=Costs!B5', '0'],
        ['=Costs!Z99', '0'],
    ];

    expect(cases.map(([formula]) => [formula, comesTo(formula)])).toEqual(cases);
});

test('what makes no sense says so', () => {
    const cases: [string, string][] = [
        ['=1/0', '#DIV/0!'],
        ['=1+"a"', '#VALUE!'],
        ['=Costs!A1:B2+1', '#VALUE!'],
        ['=Gone!A1', '#REF!'],
        ['=A0', '#REF!'],
        ['=(1', '#ERROR!'],
        ['=1 2', '#ERROR!'],
        ['=', '#ERROR!'],
        ['=WEBSERVICE("https://a.test")', '#ERROR!'],
        ['=ABS()', '#ERROR!'],
        ['=(-1)^0.5', '#NUM!'],
        ['=A1+1', '#LOOP!'],
        [`=${'('.repeat(3000)}1${')'.repeat(3000)}`, '#ERROR!'],
    ];

    expect(cases.map(([formula]) => [formula, comesTo(formula)])).toEqual(cases);
    expect(comesTo('=SUM(Costs!A1:A2)', [[1], ['=1/0']])).toBe('#DIV/0!');
});

test('a long line of cells is worked out from either end', () => {
    const down: Cell[][] = Array.from({ length: 5000 }, (_, row) => [row ? `=A${row}+1` : 1]);
    const up: Cell[][] = Array.from({ length: 5000 }, (_, row) => [
        row < 4999 ? `=A${row + 2}+1` : 1,
    ]);

    expect(comesTo('=Costs!A5000', down)).toBe('5000');
    expect(comesTo('=Costs!A1', up)).toBe('5000');

    // One that comes back to where it started has no end...
    up[4999] = ['=A1'];
    expect(comesTo('=Costs!A1', up)).toBe('#LOOP!');
});

test('nothing in it takes the browser long', () => {
    const heavy: Cell[][] = Array.from({ length: 5000 }, (_, row) => [
        1,
        `=SUM(A:A)+${row}`,
        '=SUMPRODUCT(A:A,A:A)',
    ]);
    const grows: Cell[][] = Array.from({ length: 60 }, (_, row) => [
        row ? `=A${row}&A${row}` : 'ab',
    ]);
    const stacked: Cell[][] = Array.from({ length: 390 }, (_, row) => [
        `=A${row + 2}${'+1'.repeat(2000)}`,
    ]);
    const start = performance.now();

    expect(comesTo('=Costs!B2', heavy)).toBe('5001');
    expect(comesTo('=Costs!B5000', heavy)).toBe('#LIMIT!');
    expect(comesTo('=Costs!A60', grows)).toBe('#LIMIT!');
    expect(comesTo('=COUNTIF(Costs!A1,"*a*a*a*a*a*a*a*b")', [['a'.repeat(5000)]])).toBe('0');
    comesTo('=Costs!A1', stacked);
    expect(performance.now() - start).toBeLessThan(5000);
});

test('what is left over from counting in binary makes no difference', () => {
    const book = { sheets: [{ name: 'A', rows: [['=0.1+0.2=0.3', '=0.1+0.2>0.3', '=1=2']] }] };

    expect(workOut(book)[0]).toEqual([[true, false, false]]);
});

test('only what people write as a number counts as one', () => {
    const rows = [['=" 1.5e2 "+1', '="0x10"+1', '=""+1']];
    const [[row] = []] = workOut({ sheets: [{ name: 'A', rows }] });

    expect(row?.[0]).toBe(151);
    expect(row?.slice(1).map((value) => value instanceof Wrong)).toEqual([true, true]);
});
