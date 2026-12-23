import type { Quote, Said, SentFile } from '@/lib/types';

const EXCERPT_LENGTH = 160;

/** What the box shows while someone answers a message. The server looks the message up by its key. */
export interface Answered {
    key: string;
    by: Said['by'];
    /** Who wrote it, if that's someone else. */
    writer?: string | null;
    forwarded?: boolean;
    text: string;
}

interface Written {
    key: string;
    by: Said['by'];
    writer?: string | null;
    forwarded?: boolean;
    text: string;
    files: SentFile[];
}

export function answered({ key, by, writer: other, forwarded, text, files }: Written): Answered {
    const words = by === 'assistant' ? withoutMarks(text) : text;
    const line = words.replace(/\s+/g, ' ').trim() || files.map(({ name }) => name).join(', ');

    return { key, by, writer: other, forwarded, text: [...line].slice(0, EXCERPT_LENGTH).join('') };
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

    return `${original.forwarded ? 'Forwarded' : who}: ${original.text}`;
}
