import { expect, test } from 'bun:test';

import type { Book } from '@/lib/sheets';
import { unzip } from '@/lib/unzip';
import { toXlsx } from '@/lib/xlsx';

async function partsOf(book: Book): Promise<Record<string, string>> {
    const files = await unzip(await toXlsx(book));

    return Object.fromEntries(
        await Promise.all(
            files.map(async ({ path, file }) => [
                path,
                new TextDecoder().decode(await file?.arrayBuffer()),
            ]),
        ),
    ) as Record<string, string>;
}

test('a spreadsheet is a file that Excel opens', async () => {
    const parts = await partsOf({
        sheets: [
            {
                name: 'Costs & more',
                formats: { B: 'money EUR' },
                rows: [
                    ['What', 'Price'],
                    ['Tea <b>', 3.5],
                    ['Sum', '=SUM(B2;B2)'],
                    ["'=1+1", true],
                ],
            },
            { name: 'Empty', rows: [] },
        ],
    });
    const sheet = parts['xl/worksheets/sheet1.xml'] ?? '';

    expect(Object.keys(parts)).toHaveLength(7);
    expect(parts['xl/workbook.xml']).toContain('name="Costs &amp; more"');
    expect(parts['xl/styles.xml']).toContain('formatCode="#,##0.00 &quot;EUR&quot;"');
    expect(sheet).toContain('Tea &lt;b&gt;');
    expect(sheet).toContain('<c r="B2" s="2"><v>3.5</v></c>');
    expect(sheet).toContain('<c r="B3" s="2"><f>SUM(B2,B2)</f><v>7</v></c>');
    expect(sheet).toContain('<t xml:space="preserve">=1+1</t>');
    expect(sheet).toContain('<c r="B4" s="2" t="b"><v>1</v></c>');
});

test('a formula that could do something there is only text', async () => {
    const formulas = [
        '=WEBSERVICE("https://a.test")',
        '=HYPERLINK("https://a.test","Hi")',
        "=cmd|'/c calc'!A0",
        '=[1]Other!A1',
    ];
    const parts = await partsOf({ sheets: [{ name: 'A', rows: formulas.map((one) => [one]) }] });

    expect(parts['xl/worksheets/sheet1.xml']).not.toContain('<f>');
});

test('characters that XML has no way to write are left out', async () => {
    const parts = await partsOf({ sheets: [{ name: 'A', rows: [['a\u0000\u0008b\uD800\tc']] }] });

    expect(parts['xl/worksheets/sheet1.xml']).toContain('>ab\uFFFD\tc<');
});

test('only a column with decimals shows them', async () => {
    const parts = await partsOf({
        sheets: [
            {
                name: 'A',
                formats: { A: 'percent', B: 'percent', C: 'number' },
                rows: [
                    ['a', 'b', 'c'],
                    [0.2, 0.125, 1200],
                ],
            },
        ],
    });
    const codes = [...(parts['xl/styles.xml'] ?? '').matchAll(/formatCode="([^"]*)"/g)];

    expect(codes.map(([, code]) => code)).toEqual(['0%', '0.00%', '#,##0']);
});
