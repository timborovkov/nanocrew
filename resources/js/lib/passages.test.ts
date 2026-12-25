import { describe, expect, test } from 'bun:test';

import { createElement } from 'react';
import { renderToStaticMarkup } from 'react-dom/server';
import ReactMarkdown from 'react-markdown';
import remarkGfm from 'remark-gfm';

import { splitIntoPassages } from '@/lib/passages';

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
