import { expect, test } from 'bun:test';

import { addressesIn, webAddress } from '@/lib/terminal-links';
import type { Row } from '@/lib/terminal-links';

/** A terminal of this many columns. A row that starts with `+` is the rest of the one above. */
function screen(columns: number, ...rows: string[]) {
    return (row: number): Row | undefined => {
        const text = rows[row];

        return text === undefined
            ? undefined
            : {
                  cells: [...text.replace(/^\+/, '').padEnd(columns)],
                  goesOn: text.startsWith('+'),
              };
    };
}

const textsIn = (row: number, read: (row: number) => Row | undefined) =>
    addressesIn(row, read).map(({ text }) => text);

test('an address ends before what ends its sentence', () => {
    const read = screen(60, 'See https://a.example/x?y=1, or (http://localhost:5173/).');

    expect(addressesIn(0, read)).toEqual([
        {
            text: 'https://a.example/x?y=1',
            from: { column: 4, row: 0 },
            to: { column: 26, row: 0 },
        },
        {
            text: 'http://localhost:5173/',
            from: { column: 33, row: 0 },
            to: { column: 54, row: 0 },
        },
    ]);
});

test('an address over several rows is one, from whichever row someone points at', () => {
    const wrapped = screen(12, 'https://a.ex', '+ample/abcdef', '+g', '$ ');

    for (const row of [0, 1, 2]) {
        expect(addressesIn(row, wrapped)).toEqual([
            {
                text: 'https://a.example/abcdefg',
                from: { column: 0, row: 0 },
                to: { column: 0, row: 2 },
            },
        ]);
    }

    expect(addressesIn(3, wrapped)).toEqual([]);
});

test('so is one that the program broke by itself, with a margin', () => {
    const broken = screen(16, 'Open:', '  https://a.ex', '  ample/abcdef', '  gh', '', 'Paste it:');

    expect(textsIn(1, broken)).toEqual(['https://a.example/abcdefgh']);
    expect(addressesIn(3, broken)[0]?.to).toEqual({ column: 3, row: 3 });
});

test('what only comes after an address isn’t part of it', () => {
    const address = 'https://a.ex';

    expect(textsIn(0, screen(12, address, 'and then'))).toEqual([address]);
    expect(textsIn(0, screen(12, address, 'nano@box:~$ '))).toEqual([address]);
    expect(textsIn(0, screen(12, address, 'http://b.ex'))).toEqual([address]);
    expect(textsIn(0, screen(20, address, 'word'))).toEqual([address]);
});

test('letters before an address may take two cells or two characters', () => {
    const cells = ['字', '', '🙂', '', ' ', ...'http://a.b'];
    const [address] = addressesIn(0, (row) => (row === 0 ? { cells, goesOn: false } : undefined));

    expect(address?.text).toBe('http://a.b');
    expect(address?.from.column).toBe(5);
    expect(address?.to.column).toBe(14);
});

test('only addresses for the web open, as a browser reads them', () => {
    expect(webAddress('https://bücher.example/a')).toBe('https://xn--bcher-kva.example/a');
    expect(webAddress('javascript:alert(1)')).toBeNull();
    expect(webAddress('file:///etc/passwd')).toBeNull();
    expect(webAddress('https://')).toBeNull();
});
