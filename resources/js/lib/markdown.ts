// Adapted from Rakazo (https://github.com/elie222/rakazo), Apache-2.0. Changed for Nanocrew.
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

interface Fence {
    marker: string;
    length: number;
}

/** The code fence that's still open at the end of the text. */
function openFence(markdown: string): Fence | undefined {
    let open: Fence | undefined;

    for (const line of markdown.split(/\r\n|\r|\n/)) {
        const [, run, rest = ''] = line.match(/^\s*(`{3,}|~{3,})(.*)$/) ?? [];

        if (!run) {
            continue;
        }

        const marker = run.charAt(0);

        if (!open) {
            // A backtick fence can't have backticks after it. That's inline code.
            open =
                marker === '`' && rest.includes('`') ? undefined : { marker, length: run.length };
        } else if (marker === open.marker && run.length >= open.length && rest.trim() === '') {
            open = undefined;
        }
    }

    return open;
}

/**
 * Text that's still being written, without the halves of things. A list marker, a link or a
 * table that has only just begun would otherwise be drawn as one thing and then as another.
 */
export function settleStreaming(markdown: string): string {
    const fence = openFence(markdown);

    if (fence) {
        return `${markdown}\n${fence.marker.repeat(fence.length)}`;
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
    return block
        .replace(/!\[[^\]\n]*(?:\](?:\([^)\n]*)?)?$/, '')
        .replace(/\[([^\]\n]*)\]\([^)\n]*$/, '$1')
        .replace(/!$/, '');
}

/** Close inline code, bold and strikethrough that are still open. */
function closeInline(block: string): string {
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
