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
 * What the sidebar lists: the pinned ones first, in the order people put them, then the others,
 * with the one used last on top. With a query, only those that have all of its words in a name or a
 * role, and the ones it names itself first.
 */
export function listCrew({ crew, groups, archived }: Crew, query: string): Found {
    const words = plain(query).toLowerCase().split(/\s+/).filter(Boolean);
    const chats: Listed[] = [
        ...crew.map((nano) => ({ kind: 'nano' as const, path: `/nanos/${nano.id}`, nano })),
        ...groups.map((group) => ({ kind: 'group' as const, path: `/groups/${group.id}`, group })),
    ].toSorted((a, b) => place(a) - place(b) || usedAt(b) - usedAt(a));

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

/** The lists with a pinned chat right behind another one, or first. */
export function withPlace(
    { crew, groups }: Omit<Crew, 'archived'>,
    path: string,
    after: string | null,
) {
    const { chats } = listCrew({ crew, groups, archived: [] }, '');
    const paths = chats.filter((chat) => pinnedOf(chat) !== null).map((chat) => chat.path);
    const others = paths.filter((other) => other !== path);

    // One of them was unpinned meanwhile...
    if (others.length === paths.length || (after !== null && !others.includes(after))) {
        return { crew, groups };
    }

    const order = others.toSpliced(after === null ? 0 : others.indexOf(after) + 1, 0, path);
    const change = <T extends Member | ListedGroup>(all: T[], kind: string) =>
        all.map((one) =>
            one.pinned === null ? one : { ...one, pinned: order.indexOf(`/${kind}/${one.id}`) + 1 },
        );

    return { crew: change(crew, 'nanos'), groups: change(groups, 'groups') };
}

/** How the server gets to know what a pin goes behind. */
export function placeBehind(after: string | null): Record<string, number> {
    const [, kind, id] = after?.split('/') ?? [];

    return kind ? { [kind === 'nanos' ? 'after_nano' : 'after_group']: Number(id) } : {};
}

function place(chat: Listed): number {
    return pinnedOf(chat) ?? Number.MAX_SAFE_INTEGER;
}

function usedAt(chat: Listed): number {
    return Date.parse(chat.kind === 'nano' ? chat.nano.used_at : chat.group.used_at);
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
