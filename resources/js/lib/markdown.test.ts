import { describe, expect, test } from 'bun:test';

import { createElement } from 'react';
import { renderToStaticMarkup } from 'react-dom/server';
import ReactMarkdown from 'react-markdown';
import remarkGfm from 'remark-gfm';

import {
    codeIn,
    imageHost,
    isTooMuch,
    otherSite,
    refuseHuge,
    safeUrl,
    settleStreaming,
    withoutMarks,
} from '@/lib/markdown';

describe('safeUrl', () => {
    test('keeps ordinary links', () => {
        for (const url of ['https://a.test/x?y=1#z', 'http://a.test', 'mailto:a@a.test', 'tel:1']) {
            expect(safeUrl(url)).toBe(url);
        }
    });

    test('drops everything else, however it is written', () => {
        for (const url of [
            'javascript:alert(1)',
            ' java\nscript:alert(1)',
            '\u0001javascript:alert(1)',
            'JAVASCRIPT:alert(1)',
            'data:text/html,<script>alert(1)</script>',
            'vbscript:x',
            'file:///etc/passwd',
            '//evil.test',
            '/logout',
        ]) {
            expect(safeUrl(url)).toBe('');
        }
    });
});

describe('otherSite', () => {
    test('names where a link goes when its words name another place', () => {
        for (const [words, href, site] of [
            ['https://bank.example', 'https://evil.example/login', 'evil.example'],
            ['Go to https://bank.example/login now', 'https://evil.example', 'evil.example'],
            ['bank.example', 'https://www.evil.example', 'evil.example'],
            ['WWW.Bank.example/a?b', 'https://evil.example', 'evil.example'],
            ['bank.example', 'https://bank.example.evil.test', 'bank.example.evil.test'],
            ['docs.bank.example', 'https://bank.example', 'bank.example'],
            ['https://bank\u200B．example', 'https://evil.example', 'evil.example'],
            ['https://bank。example', 'https://evil.example', 'evil.example'],
            ['https://bаnk.example', 'https://bank.example', 'bank.example'],
            ['https://bank.example', 'https://bank.example@evil.example/', 'evil.example'],
            ['ann@bank.example', 'mailto:ann@evil.example', 'evil.example'],
        ] as const) {
            expect(otherSite(words, href)).toBe(site);
        }
    });

    test('says nothing about any other link', () => {
        for (const [words, href] of [
            ['the bank', 'https://evil.example'],
            ['https://bank.example/a', 'https://bank.example/b'],
            ['www.bank.example', 'https://bank.example'],
            ['bank.example', 'https://docs.bank.example'],
            ['https://a.test/?next=https://b.test', 'https://a.test/?next=https://b.test'],
            ['README.md', 'https://code.example/README.md'],
            ['Version 3.12', 'https://code.example'],
            ['e.g. this one', 'https://code.example'],
            ['ann@bank.example', 'mailto:ann@bank.example'],
            ['https://bank.example', 'tel:123'],
        ] as const) {
            expect(otherSite(words, href)).toBeUndefined();
        }
    });

    test('takes no time for a hostile text', () => {
        const start = performance.now();

        for (const words of ['a.', 'a@', 'www.', 'https://', 'a-', ' ']) {
            otherSite(words.repeat(50_000), 'https://a.test');
        }

        expect(performance.now() - start).toBeLessThan(500);
    });
});

test('imageHost names the site, for web addresses only', () => {
    expect(imageHost('https://a.test:8080/x.png?q=secret')).toBe('a.test:8080');
    expect(imageHost('data:image/svg+xml,<svg/>')).toBeUndefined();
    expect(imageHost('/nanos/1/uploads/2')).toBeUndefined();
    expect(imageHost('https://')).toBeUndefined();
});

describe('settleStreaming', () => {
    test.each([
        ['closes a code block', 'Look:\n```js\nlet a', 'Look:\n```js\nlet a\n```'],
        ['closes a tilde block with backticks in it', '~~~\n```', '~~~\n```\n~~~'],
        [
            'closes a block with as many marks as it began with',
            '````\n```\na',
            '````\n```\na\n````',
        ],
        ['closes the last of two blocks', '```\na\n```\n~~~ b\nc', '```\na\n```\n~~~ b\nc\n~~~'],
        ['reads Windows line endings', '```js\r\na\r\n``` b\r\n', '```js\r\na\r\n``` b\r\n\n```'],
        ['leaves markers in code alone', '```\na\n-', '```\na\n-\n```'],
        ['holds back a heading underline', 'Title\n-', 'Title\n'],
        ['holds back a list marker', '- one\n- ', '- one\n'],
        ['holds back a number', 'Steps:\n\n1.', 'Steps:\n\n'],
        ['closes bold', 'This is **bo', 'This is **bo**'],
        ['closes bold that is half closed', 'This is **bold*', 'This is **bold**'],
        ['holds back an empty bold', 'This is **', 'This is '],
        ['closes inline code', 'Run `ls', 'Run `ls`'],
        ['leaves stars in code alone', 'Run `a ** b` now', 'Run `a ** b` now'],
        ['shows the text of a half link', 'See [the docs](https://a.te', 'See the docs'],
        ['shows the text of only the last link', '[a](b) [c](d', '[a](b) c'],
        ['hides a half image in a link', '[![a cat](https://a.te', '['],
        ['leaves brackets that are no link', 'Take [one] or [two', 'Take [one] or [two'],
        ['hides a half image', 'See ![a cat](https://a.te', 'See '],
        ['holds back a table heading', 'Here:\n\n| a | b |', 'Here:\n\n'],
        ['holds back a half divider', '| a | b |\n| --', ''],
    ])('%s', (_, written, shown) => {
        expect(settleStreaming(written)).toBe(shown);
    });

    test('never makes a pattern out of what was written', () => {
        const Real = globalThis.RegExp;

        // Some browsers refuse a long one, and then the page is gone...
        globalThis.RegExp = class extends Real {
            constructor(pattern: string | RegExp, flags?: string) {
                if (String(pattern).length > 1_000) {
                    throw new SyntaxError('Regular expression too large');
                }

                super(pattern, flags);
            }
        } as typeof RegExp;

        try {
            for (const mark of ['`', '~']) {
                const marks = mark.repeat(40_000);

                expect(settleStreaming(marks)).toBe(`${marks}\n${marks}`);
                expect(settleStreaming(`${marks}\na\n${marks}${mark}\nAfter`)).toBe(
                    `${marks}\na\n${marks}${mark}\nAfter`,
                );
            }
        } finally {
            globalThis.RegExp = Real;
        }
    });

    test('leaves a very long run of backticks as it is, without freezing the page', () => {
        const text = `Look: ${'`'.repeat(190_000)}b`;
        const start = performance.now();

        expect(settleStreaming(text)).toBe(text);
        expect(performance.now() - start).toBeLessThan(500);
    });

    test('gets through any number of brackets without freezing the page', () => {
        const start = performance.now();

        for (const brackets of ['[', '![', '[a](']) {
            settleStreaming(`${brackets.repeat(190_000 / brackets.length)})`);
        }

        expect(performance.now() - start).toBeLessThan(500);
    });

    test('leaves finished text alone', () => {
        for (const text of [
            'Plain text.',
            '**Bold** and `code` and [a link](https://a.test).',
            '| a | b |\n| --- | --- |\n| 1 | 2 |',
            '```\ncode\n```\n\nAfter',
            '```\ncode\n`````  \nAfter',
            'Not a block: ```a```',
            '- one\n- two',
        ]) {
            expect(settleStreaming(text)).toBe(text);
        }
    });
});

describe('text that is short to write but huge to draw', () => {
    const read = (markdown: string) => () =>
        renderToStaticMarkup(
            createElement(ReactMarkdown, { remarkPlugins: [remarkGfm, refuseHuge] }, markdown),
        );
    const table = (columns: number, rows: number) =>
        `${'|a'.repeat(columns)}|\n${'|-'.repeat(columns)}|\n${'|x|\n'.repeat(rows)}`;

    test('is refused', () => {
        expect(read(table(200, 200))).toThrow('too many parts');
        expect(read(`${table(90, 90)}\n${table(90, 90)}`)).toThrow('too many parts');
        expect(read(`[a]: https://a.test/${'z'.repeat(10_000)}\n\n${'[a] '.repeat(50)}`)).toThrow(
            'addresses',
        );
        expect(isTooMuch('*a_ '.repeat(5_000))).toBe(true);
        expect(isTooMuch('a]'.repeat(10_000))).toBe(true);
    });

    test('leaves ordinary text alone', () => {
        const ordinary = `${table(10, 100)}\n${'- **a** [b](https://a.test)\n'.repeat(200)}`;

        expect(read(ordinary)).not.toThrow();
        expect(isTooMuch(ordinary)).toBe(false);
    });
});

test('codeIn reads the code and its language, and never the parts of its tags', () => {
    const read = (markdown: string) => {
        let found = {};

        renderToStaticMarkup(
            createElement(
                ReactMarkdown,
                {
                    components: {
                        pre: ({ node }) => {
                            found = codeIn(node);

                            return null;
                        },
                    },
                },
                markdown,
            ),
        );

        return found;
    };

    expect(read('```tsx title\n<a b="c">\n\n```')).toEqual({
        text: '<a b="c">\n',
        language: 'tsx',
    });
    expect(read('```\nplain\n```')).toEqual({ text: 'plain', language: '' });
    expect(read('    indented')).toEqual({ text: 'indented', language: '' });
    expect(read('```sh\n```')).toEqual({ text: '', language: 'sh' });
    expect(codeIn()).toEqual({ text: '', language: '' });
});

describe('withoutMarks', () => {
    test('leaves only the words', () => {
        const cases: [string, string][] = [
            ['# How long\nThey keep.', 'How long\nThey keep.'],
            ['Oats ## How long do they keep', 'Oats How long do they keep'],
            [
                '| Type | Pantry |\n| --- | :---: |\n| Rolled | 2 years |',
                'Type · Pantry\nRolled · 2 years',
            ],
            [
                '| Type | Pantry | | --- | --- | | Rolled | 2 years |',
                'Type · Pantry · Rolled · 2 years',
            ],
            ['**Rolled** and *quick* and _raw_ ~~oats~~', 'Rolled and quick and raw oats'],
            ['[steel cut oats](https://a.test/b_(c) "Oats"), **raw**', 'steel cut oats, raw'],
            ['[![Oats](https://a.test/b.jpg)](https://a.test)', 'Oats'],
            ['See [steel cut oats](https://a.te', 'See steel cut oats'],
            ['Then **rolled oats ke', 'Then rolled oats ke'],
            ['> - `cargo add oats`\n---\n```sh\nls', 'cargo add oats\nls'],
            ['```They keep for a year.', 'keep for a year.'],
            ['~~~ They keep.\n~~~', 'They keep.'],
            ['```rolled oats``` keep', 'rolled oats keep'],
            ['```js\nlet a\n```', 'let a'],
            ['1\\. Oats\\*', '1. Oats*'],
        ];

        for (const [markdown, text] of cases) {
            expect(withoutMarks(markdown)).toBe(text);
        }
    });

    test('leaves everything else as it is', () => {
        for (const text of [
            'They keep.',
            'Oats | A shop',
            'C# and F# are #1',
            '2 * 3 * 4 = 24, 2**3**4',
            'snake_case_name and __init__',
            'a[0] costs 5 - 10 €',
            '<b>Oats</b>',
        ]) {
            expect(withoutMarks(text)).toBe(text);
        }
    });

    test('takes no time for a hostile page', () => {
        for (const piece of ['[', '](', '[a](', '**a ', '*a', '`', '_a', '| -', '> ', '# ']) {
            for (const before of ['', 'Oats ']) {
                expect(typeof withoutMarks(before + piece.repeat(500_000))).toBe('string');
            }
        }
    });
});
