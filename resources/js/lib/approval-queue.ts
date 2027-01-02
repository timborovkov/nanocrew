import { reveal } from '@/lib/reveal';
import { needsHands } from '@/lib/screen';
import type { Card, Look } from '@/lib/types';

/** One card, wherever a nano asks it, with what its chat would say around it. */
export interface Approval {
    nano: Look & {
        id: number;
        name: string;
        /** Whether others in its space use it too. */
        is_shared: boolean;
    };
    card: Card;
    /** How many other calls in the same step wait for the answer. */
    held: number;
    /** What the nano said along with it. */
    said: string;
    /** The group or the other chat it's asked in, or null for its nano's main chat. */
    place: { href: string; name: string } | null;
    /** The space it's in, for someone who's in several. */
    space: string | null;
    routine: string | null;
    /** The guest of an artifact who asked for it. */
    guest: { id: number; name: string; page_id: number; page: string } | null;
    since: string;
}

/** For how long a click after the cards moved may have been meant for the one before. */
const SETTLES_IN = 400;

export function approvalId(messageId: number): string {
    return `approval-${messageId}`;
}

/** Where the chat is that it was asked in. */
export function chatOf({ nano, place, guest }: Pick<Approval, 'nano' | 'place' | 'guest'>): string {
    if (guest) {
        return `/pages/${guest.page_id}`;
    }

    return place?.href ?? `/nanos/${nano.id}`;
}

/** Where and why it was asked, as far as that isn't plain. */
export function placeOf({ place, routine, space, guest }: Approval): string {
    const asker = guest && `for ${reveal(guest.name)}, a guest of “${reveal(guest.page)}”`;

    return [asker, place && `in ${place.name}`, routine && `for the routine “${routine}”`, space]
        .filter(Boolean)
        .join(' · ');
}

/** How many there are, for the bar. */
export function countText(approvals: Approval[]): string {
    const count = approvals.length;

    return count === 0 ? '' : `${count} ${count === 1 ? 'waits' : 'wait'} for you`;
}

/** The card a link is about, by the message it's in. */
export function askedFor(url: string): number | undefined {
    const card = new URLSearchParams(url.split('?')[1]?.split('#')[0]).get('card');

    return card && /^\d+$/.test(card) ? Number(card) : undefined;
}

/** What to go on with once a card is gone: the one that takes its place, or the last one. */
export function nextTo(approvals: Approval[], messageId: number): number | undefined {
    const ids = approvals.map(({ card }) => card.message_id);
    const index = ids.indexOf(messageId);

    return index === -1 ? undefined : (ids[index + 1] ?? ids[index - 1]);
}

/**
 * Whether a card that was already shown is in another place now: one above it went away or came back, or it
 * went to the end itself. What's new at the end moves nothing.
 */
export function hasMoved(before: number[], now: number[]): boolean {
    const known = new Set(before);
    const last = now.findLastIndex((id) => known.has(id));

    return now.slice(0, last + 1).some((id, index) => id !== before[index]);
}

/**
 * Whether a click came too soon after the cards moved. Nobody can have read the card that just slid under
 * the pointer, and a second click on the one before must not say yes to it. The keyboard can't slip.
 */
export function isTooSoon(event: { detail: number; timeStamp: number }, movedAt: number): boolean {
    return event.detail > 0 && event.timeStamp - movedAt < SETTLES_IN;
}

/** What to call a card when saying that it's still there. */
export function nameOfCard({ nano, card }: Approval): string {
    return needsHands(card.questions)
        ? `What ${nano.name} needs you for`
        : `Your answer to ${nano.name}`;
}
