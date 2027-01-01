import remarkGfm from 'remark-gfm';
import remarkParse from 'remark-parse';
import remarkRehype from 'remark-rehype';
import { unified } from 'unified';

import { imageHost, isTooMuch, refuseHuge } from '@/lib/markdown';

interface Part {
    type: string;
    value?: string;
    properties?: Record<string, unknown>;
    children?: Part[];
}

/** Reads Markdown as `Markdown` does. HTML stays text there too. */
const READER = unified()
    .use(remarkParse)
    .use(remarkGfm)
    .use(refuseHuge)
    .use(remarkRehype, { allowDangerousHtml: true })
    .freeze();

/**
 * The text that Markdown shows on the page, without what nobody can select there. Nothing if it's too much
 * to draw, because the page then shows it as written. `services/shown.rs` reads it alike.
 */
export function shownText(markdown: string): string | undefined {
    if (isTooMuch(markdown)) {
        return undefined;
    }

    try {
        return textIn(READER.runSync(READER.parse(markdown)));
    } catch {
        return undefined;
    }
}

/**
 * Whether these words are in a message as one piece. What's selected on the page has none of the marks or
 * addresses between them. The server asks the same in `replies.rs`, and refuses what it can't find.
 */
export function holds(text: string, part: string, isMarkdown: boolean): boolean {
    const words = onlyWords(part).trim();

    return (
        words !== '' &&
        (onlyWords(text).includes(words) ||
            (isMarkdown && onlyWords(shownText(text) ?? '').includes(words)))
    );
}

/** Letters and digits, with one space for whatever is between them. */
function onlyWords(text: string): string {
    return text.replace(/[^\p{Alphabetic}\p{N}]+/gu, ' ');
}

function textIn({ value = '', properties = {}, children = [] }: Part): string {
    // The number of a footnote, the way back from it, and the heading above them all...
    if (
        'dataFootnoteRef' in properties ||
        'dataFootnoteBackref' in properties ||
        properties.id === 'footnote-label'
    ) {
        return '';
    }

    const { alt, src } = properties;

    // Another site's image is a button until someone asks for it...
    if (typeof alt === 'string' && !imageHost(String(src))) {
        return alt;
    }

    return value + children.map(textIn).join('');
}
