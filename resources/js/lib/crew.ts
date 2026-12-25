import type { Archived, ListedGroup, Member } from '@/lib/types';

/** From how many chats on there's a field to search them. */
const MANY = 6;

/** One row of the sidebar. */
export type Listed =
    | { kind: 'nano'; path: string; nano: Member }
    | { kind: 'group'; path: string; group: ListedGroup };

export interface Crew {
    crew: Member[];
    groups: ListedGroup[];
    archived: Archived[];
}

interface Found {
    chats: Listed[];
    archived: Archived[];
}

export function hasMany({ crew, groups, archived }: Crew): boolean {
    return crew.length + groups.length + archived.length >= MANY;
}

/**
 * What the sidebar lists: the pinned ones first, in the order they were pinned. With a query, only
 * those that have all of its words in a name or a role, and the ones it names itself first.
 */
export function listCrew({ crew, groups, archived }: Crew, query: string): Found {
    const words = plain(query).toLowerCase().split(/\s+/).filter(Boolean);
    const chats: Listed[] = [
        ...crew.map((nano) => ({ kind: 'nano' as const, path: `/nanos/${nano.id}`, nano })),
        ...groups.map((group) => ({ kind: 'group' as const, path: `/groups/${group.id}`, group })),
    ].toSorted((a, b) => place(a) - place(b));

    if (words.length === 0) {
        return { chats, archived };
    }

    const has = (text: string) => {
        const lower = plain(text).toLowerCase();

        return words.every((word) => lower.includes(word));
    };

    return {
        chats: chats
            .filter((chat) => has(`${nameOf(chat)} ${aboutOf(chat)}`))
            .toSorted((a, b) => Number(has(nameOf(b))) - Number(has(nameOf(a)))),
        archived: archived.filter(({ name }) => has(name)),
    };
}

export function nameOf(chat: Listed): string {
    return chat.kind === 'nano' ? chat.nano.name : chat.group.name;
}

export function pinnedOf(chat: Listed): number | null {
    return chat.kind === 'nano' ? chat.nano.pinned : chat.group.pinned;
}

/** The lists with one chat pinned or not, for as long as the server hasn't answered. */
export function withPin({ crew, groups }: Omit<Crew, 'archived'>, chat: Listed, pinned: boolean) {
    // Behind all the others...
    const last = Math.max(0, ...[...crew, ...groups].map((one) => one.pinned ?? 0)) + 1;
    const change = <T extends Member | ListedGroup>(all: T[], id: number) =>
        all.map((one) => (one.id === id ? { ...one, pinned: pinned ? last : null } : one));

    return chat.kind === 'nano'
        ? { crew: change(crew, chat.nano.id), groups }
        : { crew, groups: change(groups, chat.group.id) };
}

function place(chat: Listed): number {
    return pinnedOf(chat) ?? Number.MAX_SAFE_INTEGER;
}

function aboutOf(chat: Listed): string {
    return chat.kind === 'nano'
        ? chat.nano.role
        : chat.group.members.map(({ name }) => name).join(' ');
}

/** Without accents, so "zoe" finds Zoë. */
function plain(text: string): string {
    return text.normalize('NFKD').replaceAll(/\p{M}/gu, '');
}
