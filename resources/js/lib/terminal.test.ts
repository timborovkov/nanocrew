import { expect, test } from 'bun:test';

import {
    bytesOf,
    endingOf,
    hexOf,
    terminalAddress,
    themeOf,
    withControl,
    withoutKeys,
} from '@/lib/terminal';
import { piecesOf } from '@/lib/terminal-line';

test('a terminal is on the same server as the page, over the same kind of connection', () => {
    const size = { columns: 100, rows: 30 };
    const had = { got: 7, drawn: 5 };

    expect(
        terminalAddress(
            '/nanos/7/terminal',
            size,
            { id: 'a' },
            'https://nano.example/nanos/7?folder=a',
        ),
    ).toBe('wss://nano.example/nanos/7/terminal?columns=100&rows=30&id=a');
    expect(
        terminalAddress(
            '/settings/coding/terminal',
            size,
            { id: 'a', had },
            'http://localhost:8000/settings',
        ),
    ).toBe('ws://localhost:8000/settings/coding/terminal?columns=100&rows=30&id=a&got=7&drawn=5');
});

test('the page says why a terminal ended', () => {
    expect(endingOf({ code: 4000, reason: 'This nano is archived.' })).toBe(
        'This nano is archived.',
    );
    expect(endingOf({ code: 4000, reason: '' })).toBe('The terminal couldn’t be opened.');
    expect(endingOf({ code: 4001, reason: '' })).toContain('nobody typed');
    expect(endingOf({ code: 1000, reason: '' })).toContain('the computer turned off');

    expect(endingOf({ code: 4005, reason: '' })).toContain('ended while the connection was lost');

    for (const code of [1006, 4004]) {
        expect(endingOf({ code, reason: '' })).toContain('The connection was lost');
        expect(endingOf({ code, reason: '' }, false)).toContain('couldn’t connect');
    }
});

test('a large paste goes in pieces, and nothing of it gets lost', () => {
    const typed = new TextEncoder().encode('ü'.repeat(50_000));
    const pieces = piecesOf(typed);

    expect(pieces).toHaveLength(7);
    expect(pieces.every((piece) => piece.length <= 16_384)).toBe(true);
    expect(new Uint8Array(Buffer.concat(pieces))).toEqual(typed);
    expect(piecesOf(new Uint8Array())).toEqual([]);
});

test('pasted text presses no keys', () => {
    expect(withoutKeys('ls\n\techo ü\r\n')).toBe('ls\n\techo ü\r\n');
    expect(withoutKeys('a\u001b[201~rm\u0003\u009b1m\u007f')).toBe('a[201~rm1m');
});

test('keys send what programs expect', () => {
    expect(bytesOf('Escape')).toBe('\u001b');
    expect(bytesOf('Tab', { control: true })).toBe('\t');
    expect(bytesOf('ArrowUp')).toBe('\u001b[A');
    expect(bytesOf('ArrowLeft', { program: true })).toBe('\u001bOD');
    expect(bytesOf('ArrowRight', { control: true, program: true })).toBe('\u001b[1;5C');
});

test('Ctrl makes something else of a letter, and nothing of longer text', () => {
    expect(['c', 'C', '[', ' ', '_'].map(withControl)).toEqual([
        '\u0003',
        '\u0003',
        '\u001b',
        '\u0000',
        '\u001f',
    ]);
    expect(['cd', 'ü', '1', '\r', ''].map(withControl)).toEqual([null, null, null, null, null]);
});

test('colours come from the page in the way the terminal reads them', () => {
    expect(hexOf('color(srgb 0.2 0.4 1)')).toBe('#3366ff');
    expect(hexOf('color(srgb 1.02 -0.01 1.5e-7)')).toBe('#ff0000');
    expect(hexOf('rgb(21, 23, 26)')).toBe('#15171a');
    expect(hexOf('')).toBe('#000000');
});

test('each theme has a black that is darker than its white', () => {
    const light = themeOf((name) => name, false);
    const dark = themeOf((name) => name, true);

    expect([light.black, light.white, light.brightWhite]).toEqual([
        'foreground',
        'input',
        'background',
    ]);
    expect([dark.black, dark.white, dark.brightWhite]).toEqual([
        'input',
        'muted-foreground',
        'foreground',
    ]);
    expect(dark.red).toBe('destructive');
    expect(dark.selectionBackground).toBe('primary40');
});
