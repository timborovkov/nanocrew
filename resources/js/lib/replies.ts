import type { Quote, Said, SentFile } from '@/lib/types';

const EXCERPT_LENGTH = 160;

/** How much of a message can be picked. The server has the same limit, in `messages.rs`. */
export const MAX_PART = 8_000;

/** What the box shows while someone answers a message. The server looks the message up by its key. */
export interface Answered {
    key: string;
    by: Said['by'];
    /** Who wrote it, if that's someone else. */
    writer?: string | null;
    forwarded?: boolean;
    text: string;
    /** The words in it that they picked, if they did. */
    part?: string;
}

interface Written {
    key: string;
    by: Said['by'];
    writer?: string | null;
    forwarded?: boolean;
    text: string;
    files: SentFile[];
}

export function answered(
    { key, by, writer: other, forwarded, text, files }: Written,
    part?: string,
): Answered {
    const words = part ?? (by === 'assistant' ? withoutMarks(text) : text);
    const line = words.replace(/\s+/g, ' ').trim() || files.map(({ name }) => name).join(', ');

    return {
        key,
        by,
        writer: other,
        forwarded,
        text: [...line].slice(0, EXCERPT_LENGTH).join(''),
        ...(part !== undefined && { part }),
    };
}

/**
 * Whether these words are in a message, in this order. What's selected on the page has none of the marks or
 * addresses between them. The server asks the same in `replies.rs`, and refuses what it can't find.
 */
export function holds(text: string, part: string): boolean {
    const words = part.match(/[\p{Alphabetic}\p{N}]+/gu) ?? [];
    let from = 0;

    return (
        words.length > 0 &&
        words.every((word) => {
            const at = text.indexOf(word, from);
            from = at + word.length;

            return at !== -1;
        })
    );
}

/** The common Markdown marks say nothing in a single line. */
function withoutMarks(text: string): string {
    return text
        .replace(/^\s*(```|~~~).*$/gm, '')
        .replace(/^\s*(#{1,6}|[-*+]|>)\s+/gm, '')
        .replace(/\[([^\]]*)\]\([^)]*\)/g, '$1')
        .replace(/\*\*|~~|`/g, '');
}

/** Whose message was answered, from where the owner sits. */
export function writer(by: Said['by'], nano: string): string {
    return by === 'user' ? 'You' : nano;
}

export function quoteText({ original }: Quote, nano: string): string {
    if (!original) {
        return 'The message this answers was removed.';
    }

    const who = original.writer ?? writer(original.by, nano);

    const words = original.is_part ? `“${original.text}”` : original.text;

    return `${original.forwarded ? 'Forwarded' : who}: ${words}`;
}
