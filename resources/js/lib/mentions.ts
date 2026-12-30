import type { Face } from '@/lib/types';

const MAX_NAME = 60;

/** An `@` someone is typing after. */
interface Typed {
    /** Where the `@` is. */
    at: number;
    /** What follows it, up to the cursor. */
    query: string;
}

/** Something to pick for it. Without a nano, it means everyone. */
export interface Choice {
    name: string;
    nano?: Face & { role?: string };
}

/** A nano picked from the list, and where its name is in the text. Two can have the same name. */
export interface Mention {
    id: number;
    name: string;
    /** Where the `@` is. */
    at: number;
}

/**
 * The picked mentions that are still there after someone changed the text, wherever they moved to.
 * `cursor` is where the change ended. One picked just now takes the place of what was at its `@`.
 */
export function keepMentions(
    mentions: Mention[],
    before: string,
    after: string,
    cursor: number,
    picked?: Mention,
): Mention[] {
    const most = Math.min(before.length, after.length - cursor);
    let kept = 0;

    while (kept < most && before.at(-1 - kept) === after.at(-1 - kept)) {
        kept += 1;
    }

    const end = before.length - kept;
    const limit = Math.min(end, after.length - kept);
    let start = 0;

    while (start < limit && before[start] === after[start]) {
        start += 1;
    }

    // What was between `start` and `end` is gone, and what came after it moved...
    const left = mentions.flatMap((mention) => {
        if (mention.at + 1 + mention.name.length <= start) {
            return [mention];
        }

        return mention.at >= end
            ? [{ ...mention, at: mention.at + after.length - before.length }]
            : [];
    });

    return picked ? [...left.filter(({ at }) => at !== picked.at), picked] : left;
}

/**
 * Whether a change only makes some words into others. An empty box has other buttons, and `/` and `@` can
 * bring up a list, so whatever has to do with those isn't.
 */
export function isPlainTyping(before: string, after: string): boolean {
    return [before, after].every((text) => /^[^/@]/.test(text.trimStart()) && !text.includes('@'));
}

/** The mention being typed at the cursor, if there is one. */
export function typedMention(text: string, cursor: number): Typed | undefined {
    const before = text.slice(0, cursor);
    const at = before.lastIndexOf('@');
    const query = before.slice(at + 1);

    // An `@` inside a word is an email address...
    if (at === -1 || /[\p{L}\p{N}]/u.test(before.charAt(at - 1))) {
        return undefined;
    }

    return query.includes('\n') || query.length > MAX_NAME ? undefined : { at, query };
}

/**
 * Who that can become. Nobody, once it's been typed in full and there's more text after it. Only a
 * group has an everyone.
 */
export function choicesFor(
    typed: Typed | undefined,
    nanos: NonNullable<Choice['nano']>[],
    isGroup: boolean,
): Choice[] {
    if (!typed) {
        return [];
    }

    const query = typed.query.toLowerCase();
    const named = nanos.map((nano) => ({ name: nano.name, nano }));

    return [...named, ...(isGroup ? [{ name: 'everyone' }] : [])].filter(({ name }) =>
        name.toLowerCase().startsWith(query),
    );
}

/** The text with that mention filled in, and where the cursor goes. */
export function fillMention(
    text: string,
    { at, query }: Typed,
    name: string,
): { text: string; cursor: number } {
    const rest = text.slice(at + 1 + query.length);
    const filled = `${text.slice(0, at)}@${name}${rest.startsWith(' ') ? '' : ' '}`;

    return { text: filled + rest, cursor: at + name.length + 2 };
}

/**
 * The nanos a message names, or nothing if it names nobody. `picked` holds the IDs of those chosen
 * from the list. The server decides who it goes to, in `actions/mentions.rs`, by the same rules.
 */
export function addressed(
    text: string,
    picked: number[],
    members: { id: number; name: string }[],
): number[] | undefined {
    const chosen = new Set(picked);
    const found = new Set<number>();
    let everyone = false;

    for (const { index } of text.matchAll(/(?<![\p{Alphabetic}\p{N}])@/gu)) {
        const rest = text.slice(index + 1);
        const fitting = members.filter(({ name }) => startsWithName(rest, name));
        const longest = Math.max(...fitting.map(({ name }) => [...name].length));
        const matches = fitting.filter(({ name }) => [...name].length === longest);
        const exact = matches.filter(({ id }) => chosen.has(id));

        // A nano called "All" is that nano, not everyone...
        everyone ||=
            matches.length === 0 &&
            (startsWithName(rest, 'everyone') || startsWithName(rest, 'all'));

        for (const { id } of exact.length > 0 ? exact : matches) {
            found.add(id);
        }
    }

    if (everyone) {
        return members.map(({ id }) => id);
    }

    return found.size > 0 ? [...found] : undefined;
}

/** Whether the text starts with this whole name, in any case. */
function startsWithName(text: string, name: string): boolean {
    const letters = [...name];
    const start = [...text.slice(0, name.length + 2)];

    // One letter at a time, because a word's last sigma is another letter in lower case...
    return (
        letters.every((letter, index) => start[index]?.toLowerCase() === letter.toLowerCase()) &&
        !/[\p{Alphabetic}\p{N}]/u.test(start[letters.length] ?? '')
    );
}

/**
 * Where the text goes on after the mentions it starts with. The server reads it the same way, in
 * `actions/mentions.rs`.
 */
export function afterMentions(text: string, names: string[]): number {
    const known = [...names, 'everyone', 'all'].toSorted((a, b) => b.length - a.length);
    let at = 0;

    for (;;) {
        const mention = at + (/^\s*@/.exec(text.slice(at))?.[0].length ?? 0);
        const name =
            mention > at && known.find((name) => startsWithName(text.slice(mention), name));

        if (!name) {
            return at;
        }

        at = mention + name.length;
        at += /^[\s,:]*/.exec(text.slice(at))?.[0].length ?? 0;
    }
}
