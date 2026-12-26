import { describe, expect, test } from 'bun:test';

import { createElement } from 'react';
import { renderToStaticMarkup } from 'react-dom/server';

import Markdown from '@/components/chat/Markdown';
import { isTooDeep } from '@/lib/nesting';

const draw = (text: string) => renderToStaticMarkup(createElement(Markdown, { text }));
const nested = (open: string, close: string, times: number) =>
    `${open.repeat(times)}b${close.repeat(times)}`;

test('a link that says another address shows where it goes', () => {
    const link = draw('[**https://bank**.example](https://evil.example/login)');

    expect(link).toContain(
        '</a><span class="text-label text-muted-foreground select-none"> (evil.example)</span>',
    );
    expect(draw('[the bank](https://evil.example/login)')).not.toContain('<span');
});

describe('text with a lot inside each other', () => {
    test.each([
        ['dashes', `${'- '.repeat(5_000)}x`],
        ['dashes that end in nothing', `${'- + '.repeat(2_500)}`],
        ['numbers', '1. '.repeat(3_300)],
        ['quotes', '>'.repeat(10_000)],
        ['quotes and lists', '> - '.repeat(2_500)],
        ['a list in a footnote', `[^a]: ${'- '.repeat(5_000)}x`],
        ['a list in what looks like code', `<div>\n\`\`\`\n\n${'- '.repeat(5_000)}x`],
        ['many deep lines', `${'- '.repeat(9)}x\n`.repeat(10_000)],
        ['many lines below a deep one', `${'> '.repeat(9)}x\n${'x\n'.repeat(90_000)}`],
        [
            'ever deeper lines',
            Array.from({ length: 440 }, (_, i) => `${'  '.repeat(i)}- a`).join('\n'),
        ],
        ['emphasis', nested('*a ', ' b*', 1_600)],
        ['emphasis without a gap', nested('*a ', 'b*', 2_000)],
        ['stars', nested('*', '*', 2_400)],
        ['strikethrough', nested('~~a ', 'b~~', 1_200)],
        ['pictures', nested('![', '](x)', 4_900)],
        ['links', nested('[', '](x)', 4_900)],
    ])('is shown as it was typed: %s', (_, text) => {
        const start = performance.now();
        const drawn = draw(text);

        expect(performance.now() - start).toBeLessThan(500);
        expect(drawn).toStartWith('<p dir="auto"');
        expect(drawn.replace(/^<p[^>]*>|<\/p>$/g, '').replaceAll('&gt;', '>')).toBe(
            text.replaceAll('<', '&lt;'),
        );
    });

    test('leaves what people really write alone', () => {
        for (const text of [
            '- one\n  - two\n    - three\n      1. four\n\n        > five',
            '>>>>>>> main',
            '- '.repeat(40),
            '* * * * * * * * * * * *',
            `**bold** and *a **b** c* and ~~d~~, snake_case_name, 2 * 3 * 4\n`.repeat(100),
            '[a [b](c) d](e) '.repeat(100),
            '[31m red [0m '.repeat(1_000),
            '- **a** [b](https://a.test)\n'.repeat(1_500),
            '*a footnote star\n\n'.repeat(500),
            `${'  - name: a\n'.repeat(2_000)}`,
        ]) {
            expect(isTooDeep(text)).toBe(false);
        }
    });
});
