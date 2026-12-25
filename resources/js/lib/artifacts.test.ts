import { describe, expect, test } from 'bun:test';

import { asImage, besideChat, fileName, fullScreen, kindsIn } from '@/lib/artifacts';

describe('the name of a file', () => {
    test('ends in what it is', () => {
        expect(fileName('Letter', 'document', null)).toBe('Letter.md');
        expect(fileName('Cup', 'drawing', null)).toBe('Cup.svg');
        expect(fileName('Slides', 'html', null)).toBe('Slides.html');
        expect(fileName('Gone', 'code', 'constructor')).toBe('Gone.txt');
        expect(fileName('Backup', 'code', 'python')).toBe('Backup.py');
        expect(fileName('Backup', 'code', 'css')).toBe('Backup.css');
        expect(fileName('Backup', 'code', 'something odd')).toBe('Backup.txt');
        expect(fileName('Backup', 'code', null)).toBe('Backup.txt');
        expect(fileName('backup.PY', 'code', 'python')).toBe('backup.py');
    });

    test('is one that every system takes', () => {
        expect(fileName('../a/b: "c"?\u202E\n', 'document', null)).toBe('a b c.md');
        expect(fileName('...', 'document', null)).toBe('Document.md');
        expect(fileName('é'.repeat(200), 'document', null)).toBe(`${'é'.repeat(80)}.md`);
    });
});

test('a drawing is an image, whatever is in it', () => {
    const address = asImage('<svg onload="a()">#%\uD800</svg>');

    expect(address).toStartWith('data:image/svg+xml;charset=utf-8,');
    expect(address).not.toMatch(/[<>"#]/);
    expect(decodeURIComponent(address)).toEndWith('<svg onload="a()">#%\uFFFD</svg>');
});

test('an artifact has an address beside its chat and one of its own', () => {
    expect(besideChat(1, 2)).toBe('/nanos/1?artifact=2');
    expect(besideChat(1, 2, 3)).toBe('/nanos/1?artifact=2&revision=3');
    expect(fullScreen(2)).toBe('/pages/2');
    expect(fullScreen(2, 3)).toBe('/pages/2?revision=3');
});

test('only the kinds there are can be chosen', () => {
    const kinds = kindsIn([{ kind: 'code' }, { kind: 'page' }, { kind: 'code' }]);

    expect(kinds.map(({ label }) => label)).toEqual(['Page', 'Code']);
});
