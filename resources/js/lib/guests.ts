import { shortDate } from '@/lib/time';

/** What someone from outside the space may do with an artifact. */
export type GuestRole = 'viewer' | 'participant';

export interface Guest {
    id: number;
    /** What they called themselves. */
    name: string;
    role: GuestRole;
    last_seen_at: string;
    /** What they came by, if it's still there. */
    link_id: number | null;
}

/** A link that still lets people in. */
export interface GuestLink {
    id: number;
    inviter: string;
    role: GuestRole;
    created_at: string;
    expires_at: string | null;
    most_uses: number | null;
    uses: number;
}

export interface FromOutside {
    guests: Guest[];
    links: GuestLink[];
}

export const ROLES: readonly { value: GuestRole; label: string }[] = [
    { value: 'viewer', label: 'Can look' },
    { value: 'participant', label: 'Can use it' },
];

/** How long a link works, in days, and for how many people. 0 is for no limit. */
export const DAYS: readonly { value: number; label: string }[] = [
    { value: 1, label: 'For a day' },
    { value: 7, label: 'For 7 days' },
    { value: 30, label: 'For 30 days' },
    { value: 0, label: 'Until you end it' },
];

export const USES: readonly { value: number; label: string }[] = [
    { value: 1, label: 'One person' },
    { value: 5, label: '5 people' },
    { value: 25, label: '25 people' },
    { value: 0, label: 'Anyone who has it' },
];

/** What's left of a link: for how many more people, and until when. */
export function leftOf({ most_uses: most, uses, expires_at: ends }: GuestLink): string {
    const people =
        most === null
            ? `${uses} joined`
            : most - uses === 1
              ? 'For one more person'
              : `For ${most - uses} more people`;

    return ends ? `${people}, until ${shortDate(ends)}` : people;
}
