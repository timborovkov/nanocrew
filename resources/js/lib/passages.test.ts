import { describe, expect, test } from 'bun:test';

import { createElement } from 'react';
import { renderToStaticMarkup } from 'react-dom/server';
import ReactMarkdown from 'react-markdown';
import remarkBreaks from 'remark-breaks';
import remarkGfm from 'remark-gfm';

import { piecesOf, splitIntoPassages } from '@/lib/passages';

/** What's in each passage, by the tags at its top. */
function passages(markdown: string): string[] {
    const tops: string[] = [];
    const list = () => (tree: { children: { children: { tagName?: string }[] }[] }) => {
        for (const { children } of tree.children) {
            tops.push(children.map(({ tagName }) => tagName ?? 'text').join(' '));
        }
    };

    renderToStaticMarkup(
        createElement(
            ReactMarkdown,
            { remarkPlugins: [remarkGfm], rehypePlugins: [splitIntoPassages, list] },
            markdown,
        ),
    );

    return tops;
}

describe('splitIntoPassages', () => {
    test.each([
        ['gives each paragraph its own', 'One.\n\nTwo.\n\nThree.', ['p', 'p', 'p']],
        ['keeps lines of one paragraph together', 'One.\nStill one.', ['p']],
        ['keeps a list with the words before it', 'Do this:\n\n- a\n- b\n\nDone.', ['p ul', 'p']],
        ['keeps paragraphs in a list item in it', '1. a\n\n   more\n\n2. b', ['ol']],
        ['keeps empty lines in code', 'Run:\n\n```\na\n\nb\n```', ['p pre']],
        ['keeps a table whole', '| a |\n| - |\n| b |\n\nSo.', ['table', 'p']],
        ['keeps a heading with what follows', '# A\n\n## B\n\nText.\n\nMore.', ['h1 h2 p', 'p']],
        ['splits at a line instead of drawing it', 'One.\n\n---\n\n- a', ['p', 'ul']],
    ])('%s', (_, markdown, expected) => {
        expect(passages(markdown)).toEqual(expected);
    });

    test('keeps a message that is only a line', () => {
        const html = renderToStaticMarkup(
            createElement(ReactMarkdown, { rehypePlugins: [splitIntoPassages] }, '---'),
        );

        expect(html).toBe('<hr/>');
    });

    test('still shows HTML as text', () => {
        const html = renderToStaticMarkup(
            createElement(
                ReactMarkdown,
                { rehypePlugins: [splitIntoPassages] },
                '<b>hi</b>\n\nBye',
            ),
        );

        expect(html).not.toContain('<b>');
        expect(html).toContain('&lt;b&gt;');
    });
});

describe('piecesOf', () => {
    const textsOf = (markdown: string) => piecesOf(markdown).map(({ text }) => text);
    const html = (markdown: string) =>
        renderToStaticMarkup(
            createElement(
                ReactMarkdown,
                { remarkPlugins: [remarkGfm, remarkBreaks], rehypePlugins: [splitIntoPassages] },
                markdown,
            ),
        );

    test('leaves what was there alone as more is written', () => {
        expect(textsOf('One.\n\nTwo:\n\n- a\n\n**Three** is next.\n\nFo')).toEqual([
            'One.\n\n',
            'Two:\n\n- a\n\n',
            '**Three** is next.\n\n',
            'Fo',
        ]);
    });

    test.each([
        ['a heading', '# A\n\nText.\n\nB\n===\n\nText.\n\nMore.'],
        [
            'lists and quotes',
            '1. a\n\n   more\n\n2. b\n\nText.\n\n> q\n\nText.\n\n- a\n\n  b\n\nEnd.',
        ],
        [
            'code with empty lines',
            'Run:\n\n```sh\na\n\nb\n```\n\nText.\n\n~~~\n```\n\nc\n\n~~~\n\nEnd.',
        ],
        ['code in a list', '- ```\n  a\n\n  b\n  ```\n\nText.\n\n```\na\n\nb\n```\n\nEnd.'],
        ['a longer fence', '````\n```\n\na\n\n```\n\nb\n````\n\nEnd.'],
        ['a line between passages', 'One.\n\n---\n\nTwo.\n\n***\n\nThree.\n\n***'],
        ['a link by name', 'See [it][a].\n\nText.\n\n[a]: https://example.com'],
        ['a footnote', 'See.[^1]\n\nText.\n\n[^1]: There.\n\nEnd.'],
        ['HTML', 'One.\n\n<!-- a\n\nb\n\n-->\n\nTwo.\n\n<div>\n\nThree.\n\n</div>'],
        ['a table without lines around it', 'One.\n\na | b\n- | -\nc | d\n\nTwo.\n\nThree.'],
        ['a table', 'One.\n\n| a | b |\n| - | - |\n| c | d |\n\nTwo.\n\nThree.'],
    ])('draws the same with %s, however far it is written', (_, markdown) => {
        for (let end = 1; end <= markdown.length; end++) {
            const text = markdown.slice(0, end);

            expect(textsOf(text).join('')).toBe(text);
            expect(textsOf(text).map(html).join('')).toBe(html(text));
        }
    });
});
