import { isTooDeep } from '@/lib/nesting';

const SAFE_LINK = /^(?:https?|mailto|tel):/i;

/** A link a model may offer. Anything else, such as `javascript:`, loses its address. */
export function safeUrl(url: string): string {
    const value = withoutHidden(url);

    return SAFE_LINK.test(value) ? value : '';
}

/** Browsers skip spaces and control characters in an address, so a check has to as well. */
function withoutHidden(url: string): string {
    return Array.from(url)
        .filter((char) => char > ' ' && char !== '\u007f')
        .join('');
}

/** The site an image would be loaded from, if it's one that may be loaded at all. */
export function imageHost(src: string): string | undefined {
    if (!/^https?:/i.test(src)) {
        return undefined;
    }

    try {
        return new URL(src).host;
    } catch {
        return undefined;
    }
}

const NAMED_SITE =
    /(?:https?:\/\/|www\.)\s*(?:[^\s/?#@]*@)?([^\s/?#@:]+)|^\s*(?:[^\s/?#@:]*@)?((?:[\p{L}\p{N}-]+\.)+[\p{L}-]{2,})(?=[:/?#\s]|$)\S*\s*$/iu;
/** Also how the name of a site can end, but people mean the file. */
const FILE =
    /\.(?:css|csv|go|html?|jpe?g|js|json|jsx|md|pdf|png|py|rb|rs|sh|sql|svg|toml|ts|tsx|txt|xml|ya?ml|zip)$/i;

/** Where a link really goes, if its words name another site. */
export function otherSite(words: string, href: string): string | undefined {
    // Without what can't be seen, and with the dots and slashes that browsers read as such...
    const [, address, name] =
        words
            .normalize('NFKC')
            .replaceAll('\u3002', '.')
            .replace(/\p{Cf}/gu, '')
            .match(NAMED_SITE) ?? [];
    const named = address ?? (name && !FILE.test(name) ? name : undefined);
    const site = siteOf(href);

    if (!named || !site) {
        return undefined;
    }

    const shown = siteOf(`https://${named}`);

    // Someone's own `docs.` or `www.` is no surprise...
    return shown && (site === shown || site.endsWith(`.${shown}`)) ? undefined : site;
}

function siteOf(href: string): string | undefined {
    try {
        const { protocol, hostname, pathname } = new URL(href);
        const host = protocol === 'mailto:' ? pathname.split('@').at(-1) : hostname;

        return host?.replace(/^www\./, '') || undefined;
    } catch {
        return undefined;
    }
}

/** The marks that end the code block this text stops in, if it does. */
function missingFence(markdown: string): string | undefined {
    let open: string | undefined;

    for (const line of markdown.split(/[\r\n\u2028\u2029]/)) {
        const text = line.trim();
        // Counted, and never turned into a pattern, because a model can write any number of them...
        const marks = text.match(/^(?:`+|~+)/)?.[0] ?? '';
        const rest = text.slice(marks.length);

        if (open) {
            if (rest === '' && marks.length >= open.length && marks[0] === open[0]) {
                open = undefined;
            }
        } else if (marks.length >= 3 && !(marks[0] === '`' && rest.includes('`'))) {
            // Backticks after backticks are code inside a line instead...
            open = marks;
        }
    }

    return open;
}

/**
 * Text that's still being written, without the halves of things. A list marker, a link or a
 * table that has only just begun would otherwise be drawn as one thing and then as another.
 */
export function settleStreaming(markdown: string): string {
    const fence = missingFence(markdown);

    if (fence) {
        return `${markdown}\n${fence}`;
    }

    const gap = markdown.lastIndexOf('\n\n');
    const start = gap === -1 ? 0 : gap + 2;
    const block = withoutHalfTable(withoutHalfMarker(markdown.slice(start)));

    return markdown.slice(0, start) + closeInline(withoutHalfLink(block));
}

/** Drop a last line that is only a marker, which could still become anything. */
function withoutHalfMarker(block: string): string {
    return block.replace(/(^|\n)[ \t]*(?:[-=*_#>|~`+]+|\d+[.)]?)[ \t]*$/, '$1');
}

/** Hold back a table until the row under its heading is complete, because that makes it one. */
function withoutHalfTable(block: string): string {
    const lines = block.split('\n');
    const first = lines.findIndex((line) => /^\s*\|/.test(line));

    if (first === -1 || lines.length - first > 2) {
        return block;
    }

    const divider = lines[first + 1];

    return divider && /^\s*\|(?:\s*:?-+:?\s*\|)+\s*$/.test(divider)
        ? block
        : lines.slice(0, first).join('\n');
}

/** Show a link's text until its address is complete, and nothing of a half-written image. */
function withoutHalfLink(block: string): string {
    const start = block.lastIndexOf('\n') + 1;
    let line = block.slice(start);
    const image = findHalf('![', line);

    if (image) {
        line = line.slice(0, image.start);
    }

    const link = findHalf('[', line);

    if (link?.hasAddress) {
        line = line.slice(0, link.start) + line.slice(link.start + 1, link.end);
    }

    return block.slice(0, start) + line.replace(/!$/, '');
}

interface Half {
    start: number;
    /** Where its text ends. */
    end: number;
    hasAddress: boolean;
}

/**
 * The first link or image in a line that isn't complete. It's found bracket by bracket, because a
 * pattern would read the rest of the line again for every bracket that a model writes.
 */
function findHalf(opening: '[' | '![', line: string): Half | undefined {
    const lastClosed = line.lastIndexOf(')');
    let from = 0;

    for (const text of line.split(']')) {
        const end = from + text.length;
        const hasAddress = line[end + 1] === '(' && end > lastClosed;
        const start = text.indexOf(opening);

        if (start !== -1 && (hasAddress || end >= line.length - 1)) {
            return { start: from + start, end, hasAddress };
        }

        from = end + 1;
    }

    return undefined;
}

const LONG_RUN = '`'.repeat(100);

/** Close inline code, bold and strikethrough that are still open. */
function closeInline(block: string): string {
    // Pairing up a run this long takes the browser seconds, and nobody means one as code...
    if (block.includes(LONG_RUN)) {
        return block;
    }

    const withoutCode = block.replace(/(`+)(?:(?!\1)[\s\S])*?\1/g, '');
    const tick = withoutCode.match(/`+/)?.[0];

    if (tick) {
        return block.endsWith(tick) ? block.slice(0, -tick.length) : block + tick;
    }

    return ['**', '~~'].reduce((text, mark) => {
        if (withoutCode.split(mark).length % 2 === 1) {
            return text;
        }

        return text.endsWith(mark)
            ? text.slice(0, -mark.length)
            : `${text.trimEnd()}${text.endsWith('*') && mark === '**' ? '*' : mark}`;
    }, block);
}

/** More than this takes the browser too long to read or to draw. */
const MAX_LENGTH = 200_000;
const MAX_MARKS = 5_000;
const MAX_PARTS = 10_000;
const MAX_ADDRESSES = 100_000;
/** React and the browser go into each part from the one around it, and give up at some depth. */
const MAX_DEPTH = 100;

interface Node {
    type: string;
    identifier?: string;
    url?: string;
    title?: string | null;
    children?: Node[];
}

/** Whether text is too much to even read. Unmatched marks and deep lists take the parser quadratic time. */
export function isTooMuch(markdown: string): boolean {
    return (
        markdown.length > MAX_LENGTH ||
        (markdown.match(/[*_~\]]/g)?.length ?? 0) > MAX_MARKS ||
        isTooDeep(markdown)
    );
}

/**
 * A remark plugin that refuses text which is short to write but huge to draw. A table is filled
 * up to the width of its heading, and every link by name repeats the whole address.
 */
export function refuseHuge() {
    return (tree: Node): void => {
        const addresses = new Map<string | undefined, number>();
        const references: (string | undefined)[] = [];
        const left = [{ node: tree, depth: 0 }];
        let parts = 0;

        for (let next = left.pop(); next; next = left.pop()) {
            const { node, depth } = next;
            const children = node.children ?? [];

            parts +=
                node.type === 'table' ? children.length * (children[0]?.children?.length ?? 0) : 1;

            if (node.type === 'definition') {
                const length = (node.url?.length ?? 0) + (node.title?.length ?? 0);
                addresses.set(node.identifier, length);
            } else if (node.type === 'linkReference' || node.type === 'imageReference') {
                references.push(node.identifier);
            }

            if (parts > MAX_PARTS) {
                throw new RangeError('This text has too many parts to draw.');
            }

            if (depth > MAX_DEPTH) {
                throw new RangeError('This text has too much inside each other to draw.');
            }

            for (const child of children) {
                left.push({ node: child, depth: depth + 1 });
            }
        }

        const total = references.reduce((sum, name) => sum + (addresses.get(name) ?? 0), 0);

        if (total > MAX_ADDRESSES) {
            throw new RangeError('This text repeats too many addresses to draw.');
        }
    };
}

interface Words {
    value?: string;
    children?: object[];
}

/** What's written in a part, whatever that looks like. */
export function wordsIn({ value = '', children = [] }: Words = {}): string {
    return value + children.map(wordsIn).join('');
}

interface Element {
    properties?: Record<string, unknown>;
    children?: { type: string; value?: string }[];
}

/** The code in a block, and what its fence says it's written in. */
export function codeIn(pre?: { children: object[] }): { text: string; language: string } {
    const { properties, children = [] }: Element = pre?.children[0] ?? {};
    const classes = Array.isArray(properties?.className) ? properties.className : [];
    const named = classes.map(String).find((name) => name.startsWith('language-'));

    return {
        text: children
            .map(({ value = '' }) => value)
            .join('')
            .replace(/\n$/, ''),
        language: named?.slice('language-'.length) ?? '',
    };
}

/** Markdown as plain text, for a few lines out of a page that may stop in the middle of anything. */
export function withoutMarks(markdown: string): string {
    const lines = markdown
        .split(/\r?\n/)
        .map(withoutLineMarks)
        .filter((line) => line !== '');

    return (
        withoutLinks(withoutLinks(lines.join('\n')))
            // Only from the first of several marks, or many of them would take forever...
            .replace(/(?<!`)`+([^`\n]+)`+/g, '$1')
            .replace(/(?<![\w*])\*\*([^*\n]+)\*\*(?![\w*])/g, '$1')
            .replace(/(?<![\w*])\*([^*\s][^*\n]*)\*(?![\w*])/g, '$1')
            .replace(/(?<![\w_])_([^_\s][^_\n]*)_(?![\w_])/g, '$1')
            .replace(/(?<![\w~])~~([^~\n]+)~~(?![\w~])/g, '$1')
            .replace(/(?<!\S)(?:\*\*|~~)(?=\w)/g, '')
            .replace(/\\([\\`*_{}[\]()#+.!|>~-])/g, '$1')
    );
}

function withoutLineMarks(line: string): string {
    const text = withoutFence(line.trim())
        .replace(/^(?:>\s*)+/, '')
        .replace(/^[-*+]\s+/, '')
        .replace(/^#{1,6}\s+/, '')
        // Some services put a whole page on one line...
        .replace(/(\s)#{2,6}\s+/g, '$1');
    const isTable = text.startsWith('|') || /\|\s*:?-{3,}/.test(text);

    if (!isTable) {
        return /^(?:[-*_]\s*){3,}$/.test(text) ? '' : text;
    }

    return text
        .split('|')
        .map((cell) => cell.trim())
        .filter((cell) => cell !== '' && !/^:?-{2,}:?$/.test(cell))
        .join(' · ');
}

/** What's on the line where a code block begins or ends, without the language it names. */
function withoutFence(line: string): string {
    const [, marks, language = '', rest = ''] = /^(`{3,}|~{3,})([\w+#.-]*)(.*)$/.exec(line) ?? [];

    if (!marks) {
        return line;
    }

    // Marks that end on the same line are around a few words instead...
    return rest.includes(marks) ? language + rest.replace(marks, '') : rest.trim();
}

/** The words of links and pictures, without where they lead. The last one may have been cut off. */
function withoutLinks(text: string): string {
    return text.replace(/!?\[([^[\]]*)\]\((?:[^()\n]|\([^()\n]*\))*(?:\)|$)/g, '$1');
}
