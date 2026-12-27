import { shownText } from '@/lib/shown';

export interface Answer {
    key: string;
    name: string;
    /** In Markdown. */
    text: string;
}

/** Enough to know what it's about. The rest is in the chat, where they can go through it as they like. */
const MOST = 500;

/** What a screen reader says about an answer. */
export function spoken({ name, text }: Answer): string {
    const words = (shownText(text) ?? text).replace(/\s+/g, ' ').trim();

    if (words.length <= MOST) {
        return `${name}: ${words}`;
    }

    const end = words.lastIndexOf(' ', MOST);

    return `${name}: ${words.slice(0, end > 0 ? end : MOST)}…`;
}
