import { keepMentions } from '@/lib/mentions';
import type { Mention } from '@/lib/mentions';
import { shownText } from '@/lib/shown';
import type { Quote, Said, SentFile } from '@/lib/types';

const EXCERPT_LENGTH = 160;

/** How much of a message can be picked. The server has the same limit, in `messages.rs`. */
export const MAX_PART = 8_000;

/** How many messages, or parts of them, one can answer. The server has the same limit, in `messages.rs`. */
export const MAX_REPLIES = 20;

/** What the box shows while someone answers a message. The server looks the message up by its key. */
export interface Answered {
    key: string;
    by: Said['by'];
    /** Who wrote it, if that's someone else, or a nano in a group. */
    writer?: string | null;
    /** The nano in a group that wrote it. */
    nano?: number;
    forwarded?: boolean;
    text: string;
    /** The words in it that they picked, if they did. */
    part?: string;
}

/** Something a message answers, with what's written under it. */
export interface Reply extends Answered {
    /** Missing for the last one, whose answer is what's in the box. */
    said?: string;
    mentions?: Mention[];
}

/** The words of a message, with what each part of them answers. */
export interface Words {
    replies: Reply[];
    /** The answer to the last of them, or all there is. */
    text: string;
    /** The nanos picked for `text`. */
    mentions: Mention[];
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

type Author = Pick<Answered, 'by' | 'writer' | 'forwarded'>;

export function whoWrote({ by, writer: other, forwarded }: Author, nano: string): string {
    return forwarded ? 'Forwarded' : (other ?? writer(by, nano));
}

/**
 * The name to show at each of these quotes. It's left out where it's clear: for the nano whose chat this is,
 * and where the one before has the same.
 */
export function namesIn(authors: (Author | null)[], nano: string): (string | undefined)[] {
    const names = authors.map((author) => author && whoWrote(author, nano));

    return names.map((name, index) =>
        name && name !== (index === 0 ? nano : names[index - 1]) ? name : undefined,
    );
}

type Part = Pick<Words, 'text' | 'mentions'>;

const NOTHING: Part = { text: '', mentions: [] };

/** What's under each reply, the last one included. */
function partsOf({ replies, text, mentions }: Words): Part[] {
    return replies.map(({ said = '', mentions: picked = [] }, index) =>
        index === replies.length - 1 ? { text, mentions } : { text: said, mentions: picked },
    );
}

function withParts(replies: Reply[], parts: Part[]): Words {
    const { text, mentions } = parts.at(-1) ?? NOTHING;

    return {
        replies: replies.map(({ said: _, mentions: __, ...answers }, index) => {
            const part = parts[index] ?? NOTHING;

            return index === replies.length - 1 || !part.text
                ? answers
                : { ...answers, said: part.text, mentions: part.mentions };
        }),
        text,
        mentions,
    };
}

/** One after the other. */
function together(one: Part, other: Part): Part {
    const text = [one.text, other.text].filter(Boolean).join('\n');
    const moved = text.length - other.text.length;

    return {
        text,
        mentions: [
            ...one.mentions,
            ...other.mentions.map((mention) => ({ ...mention, at: mention.at + moved })),
        ],
    };
}

/** Answer something else from here on. What's written so far stays under what it was for. */
export function answerNext(words: Words, answers: Answered): Words {
    const last = words.replies.at(-1);

    if (last?.key === answers.key && last.part === answers.part) {
        return words;
    }

    return last
        ? withParts([...words.replies, answers], [...partsOf(words), NOTHING])
        : { ...words, replies: [answers] };
}

/** Answer that one no more. The words under it stay, after those before them. */
export function dropReply(words: Words, dropped: number): Words {
    const parts = partsOf(words);
    const [gone = NOTHING] = parts.splice(dropped, 1);
    const near = Math.max(0, dropped - 1);
    const other = parts[near];

    if (!other) {
        return { ...words, replies: [] };
    }

    parts[near] = dropped === 0 ? together(gone, other) : together(other, gone);

    return withParts(
        words.replies.filter((_, index) => index !== dropped),
        parts,
    );
}

/** Change what's under an earlier one. `cursor` is where the change ended. */
export function rewrite(words: Words, changed: number, text: string, cursor: number): Words {
    return {
        ...words,
        replies: words.replies.map((reply, index) =>
            index === changed
                ? {
                      ...reply,
                      said: text,
                      mentions: keepMentions(reply.mentions ?? [], reply.said ?? '', text, cursor),
                  }
                : reply,
        ),
    };
}

/** Two messages in one, the first one first. */
export function inOne(one: Words, other: Words): Words {
    if (one.replies.length === 0 || other.replies.length === 0) {
        const [before, after] = [
            one.replies.length === 0 ? [one] : partsOf(one),
            other.replies.length === 0 ? [other] : partsOf(other),
        ];
        const [first = NOTHING, ...rest] = after;
        const last = before.at(-1) ?? NOTHING;
        const replies = [...one.replies, ...other.replies];
        const parts = [...before.slice(0, -1), together(last, first), ...rest];

        return replies.length > 0
            ? withParts(replies, parts)
            : { replies, ...together(one, other) };
    }

    return withParts([...one.replies, ...other.replies], [...partsOf(one), ...partsOf(other)]);
}

/** All that's written, as the server puts it together in `replies.rs`. */
export function wholeText({ replies, text }: Pick<Words, 'replies' | 'text'>): string {
    return replies.length === 0
        ? text
        : [...replies.slice(0, -1).map(({ said = '' }) => said), text]
              .map((part) => part.trim())
              .filter(Boolean)
              .join('\n\n');
}

/** Everyone picked for any part of it. */
export function pickedIn({ replies, mentions }: Pick<Words, 'replies' | 'mentions'>): number[] {
    const all = [...replies.flatMap((reply) => reply.mentions ?? []), ...mentions];

    return [...new Set(all.map(({ id }) => id))];
}

/** A part of a message, with what it answers. */
export interface Answer {
    /** Different for each part of one message, also when two answer the same. */
    id: string;
    quote?: Quote;
    text: string;
}

/** Names for these, also when two of them answer the same words. */
export function idsOf(replies: Pick<Reply, 'key'>[]): string[] {
    return replies.map(({ key }, index) => {
        const before = replies.slice(0, index).filter((other) => other.key === key).length;

        return `${key} ${before}`;
    });
}

/** The parts of a message that was sent, each with what it answers. */
export function answersIn(text: string, quotes: Quote[]): Answer[] {
    if (quotes.length < 2) {
        return [{ id: 'all', quote: quotes[0], text }];
    }

    const ids = idsOf(quotes);

    return quotes.map((quote, index) => ({
        id: ids[index] ?? '',
        quote,
        text: text.slice(quote.at, quotes[index + 1]?.at).trim(),
    }));
}

/** The same for one that's on its way. */
export function answersBeingSent(words: Words): Answer[] {
    const ids = idsOf(words.replies);
    const parts = partsOf(words);

    return words.replies.length === 0
        ? [{ id: 'all', text: words.text.trim() }]
        : words.replies.map(({ key, by, writer: other, forwarded, text, part }, index) => ({
              id: ids[index] ?? '',
              quote: {
                  key,
                  at: 0,
                  original: {
                      by,
                      writer: other ?? null,
                      forwarded: forwarded ?? false,
                      text,
                      is_part: part !== undefined,
                  },
              },
              text: parts[index]?.text.trim() ?? '',
          }));
}
