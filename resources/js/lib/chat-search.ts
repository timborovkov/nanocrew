import { router, usePage } from '@inertiajs/react';
import { useEffect, useEffectEvent } from 'react';

import { isLetter, isMac } from '@/lib/platform';
import { shortTime } from '@/lib/time';
import type { Face } from '@/lib/types';

/** What a search found, as the server sends it. */
export interface Results {
    /** Newest first. */
    found: Found[];
    /** The chats they're in. */
    chats: Place[];
    /** How many to ask for to see more, if there are any. */
    more: number | null;
}

/** A message that has the words. */
export interface Found {
    /** The address of its chat. */
    chat: string;
    /** Its key there. */
    key: string;
    by: { kind: 'you' } | { kind: 'person' | 'nano'; name: string } | { kind: 'mail' };
    /** The part of it with the words. */
    excerpt: { text: string; hit: boolean }[];
    at: string;
}

export interface Place {
    path: string;
    name: string;
    /** The nano it's with, if it's another chat than its main one. */
    with: string | null;
    /** For someone who has several. */
    space: string | null;
    archived: boolean;
    faces: Face[];
    is_group: boolean;
}

export const SEARCH = '/search';

/** The field on the search page. */
export const SEARCH_FIELD = 'search-words';

export function searchFor(words: string): string {
    const query = words.trim();

    return query ? `${SEARCH}?${new URLSearchParams({ q: query }).toString()}` : SEARCH;
}

/** Where a chat shows a message. */
export function addressOf({ chat, key }: Found): string {
    return `${chat}?${new URLSearchParams({ around: key }).toString()}`;
}

/** When it was said. Unlike in the list of chats, that's often years ago. */
export function whenOf({ at }: Found, now = new Date()): string {
    const date = new Date(at);
    const isLongAgo = now.getTime() - date.getTime() > 300 * 86_400_000;

    return isLongAgo
        ? date.toLocaleDateString([], { day: 'numeric', month: 'short', year: 'numeric' })
        : shortTime(at, now);
}

/** Who said it. In the chat of one nano, its own name is there already. */
export function writerOf({ by }: Found, place: Place): string | undefined {
    switch (by.kind) {
        case 'you':
            return 'You';
        case 'mail':
            return 'Mail';
        default:
            return by.kind === 'nano' && !place.is_group && by.name === (place.with ?? place.name)
                ? undefined
                : by.name;
    }
}

/** The pieces of an excerpt, each with where it begins. */
export function placed({ excerpt }: Found): { text: string; hit: boolean; start: number }[] {
    let start = 0;

    return excerpt.map(({ text, hit }) => {
        start += text.length;

        return { text, hit, start: start - text.length };
    });
}

/** What a screen reader says once the results are there. */
export function countOf({ found, more }: Results): string {
    if (found.length === 0) {
        return 'No messages found';
    }

    return more
        ? `The newest ${found.length} messages`
        : `${found.length} ${found.length === 1 ? 'message' : 'messages'}`;
}

type Press = Pick<
    KeyboardEvent,
    | 'key'
    | 'code'
    | 'ctrlKey'
    | 'metaKey'
    | 'altKey'
    | 'shiftKey'
    | 'isComposing'
    | 'defaultPrevented'
>;

/** Ctrl+K, and on a Mac only Cmd+K, because Ctrl+K deletes the rest of a line there. */
export function isSearchKey(press: Press, isMac: boolean): boolean {
    const [wanted, other] = isMac ? [press.metaKey, press.ctrlKey] : [press.ctrlKey, press.metaKey];

    return (
        isLetter(press, 'k') &&
        wanted &&
        !other &&
        !press.altKey &&
        !press.shiftKey &&
        !press.isComposing &&
        !press.defaultPrevented
    );
}

/** Opens the search from anywhere, unless the key is for a terminal, a screen or something that's open on top. */
export function useSearchKey(): void {
    const { url } = usePage();
    const press = useEffectEvent((event: KeyboardEvent) => {
        const isElsewhere =
            event.target instanceof Element &&
            event.target.closest('[role="dialog"], [role="alertdialog"], .xterm');

        if (!isSearchKey(event, isMac()) || isElsewhere) {
            return;
        }

        // Browsers have something of their own on it...
        event.preventDefault();

        if (url.split('?')[0] === SEARCH) {
            const field = document.getElementById(SEARCH_FIELD);

            if (field instanceof HTMLInputElement) {
                field.select();
            }
        } else {
            router.visit(SEARCH);
        }
    });

    useEffect(() => {
        const listen = (event: KeyboardEvent) => press(event);

        document.addEventListener('keydown', listen);

        return () => document.removeEventListener('keydown', listen);
    }, []);
}
