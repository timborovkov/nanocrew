import { shortDate } from '@/lib/time';

/** What someone from outside the space may do with an artifact. */
export type GuestRole = 'viewer' | 'participant' | 'editor' | 'admin';

/** What those who decide about guests see of each. */
export interface GuestCard {
    id: number;
    /** What they called themselves. */
    name: string;
    role: GuestRole;
    last_seen_at: string;
    /** What they came by, if it's still there. */
    link_id: number | null;
}

export interface Guest extends GuestCard {
    /** The guest who let them in, if one did and is still there. */
    let_in_by: string | null;
    /** Who pays for what they write to the nano, and reads it. Nobody once that person left the space. */
    payer_id: number | null;
    payer: string | null;
    has_written: boolean;
    /** Another one whenever there's more to read of what they wrote. Only for whoever pays. */
    latest: string | null;
}

/** A link that still lets people in. */
export interface GuestLink {
    id: number;
    inviter: string;
    /** Whether a guest made it. */
    by_guest: boolean;
    role: GuestRole;
    created_at: string;
    expires_at: string | null;
    most_uses: number | null;
    uses: number;
}

export interface FromOutside {
    guests: Guest[];
    links: GuestLink[];
    /** How often each guest may write to the nano in a day. */
    messages_a_day: number;
    /** What it means for whoever looks when guests they invited write. */
    costs: { has_no_limit: boolean; can_answer: boolean };
}

/** What a guest who decides about the others gets. */
export interface Managed {
    guests: (GuestCard & { is_me: boolean })[];
    links: GuestLink[];
    /** Who pays for those they invite. Without one, they can't. */
    payer: string | null;
}

/** What a link can give. */
export const ROLES: readonly { value: GuestRole; label: string }[] = [
    { value: 'viewer', label: 'Can look' },
    { value: 'participant', label: 'Can use it' },
    { value: 'editor', label: 'Can edit' },
];

/** What someone can be once they joined. Only people in the space pick the last one. */
export const ALL_ROLES: typeof ROLES = [...ROLES, { value: 'admin', label: 'Can manage' }];

export function labelOf(role: GuestRole): string {
    return ALL_ROLES.find(({ value }) => value === role)?.label ?? '';
}

/** Whether they may have the nano change the artifact. */
export const mayEdit = (role: GuestRole) => role === 'editor' || role === 'admin';

/** What a role means, for the nano and the kind of artifact it's about. */
export function meaningOf(role: GuestRole, nano: string, isApp: boolean): string {
    const uses = isApp
        ? `They can also comment, change what it saves for everyone, and write to ${nano} about it.`
        : `They can also comment, and write to ${nano} about it.`;

    return {
        viewer: isApp
            ? 'They see it as it changes, with the comments and what it saved for everyone.'
            : 'They see it as it changes, with the comments.',
        participant: uses,
        editor: `They can also have ${nano} change it, and go back to older versions. What they have it do runs for everyone who opens this, so only pick it for someone you trust.`,
        admin: 'They can also invite others, decide what guests may do, and delete this for everyone.',
    }[role];
}

const A_DAY = [0, 10, 30, 100, 500];

/** How often a guest may write in a day, with what's set now. */
export function limitsWith(now: number): { value: number; label: string }[] {
    return [...new Set([...A_DAY, now])]
        .sort((one, other) => one - other)
        .map((value) => ({ value, label: value === 0 ? 'None' : `${value} a day` }));
}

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
              ? '1 more person'
              : `${most - uses} more people`;

    return ends ? `${people}, until ${shortDate(ends)}` : people;
}
