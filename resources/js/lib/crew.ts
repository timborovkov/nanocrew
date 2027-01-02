import { reveal } from '@/lib/reveal';
import type { Archived, ListedGroup, Member, PinnedPage } from '@/lib/types';

/** From how many chats on there's a field to search them. */
const MANY = 6;

/** One row of the sidebar. */
export type Listed =
    | { kind: 'nano'; path: string; nano: Member }
    | { kind: 'group'; path: string; group: ListedGroup }
    /** Only there while it's pinned. */
    | { kind: 'page'; path: string; page: PinnedPage };

export interface Crew {
    crew: Member[];
    groups: ListedGroup[];
    pages: PinnedPage[];
    archived: Archived[];
}

interface Found {
    chats: Listed[];
    archived: Archived[];
}

export function hasMany({ crew, groups, pages, archived }: Crew): boolean {
    return crew.length + groups.length + pages.length + archived.length >= MANY;
}

/**
 * What the sidebar lists: the pinned ones first, in the order people put them, then the others,
 * with the one used last on top. With a query, only those that have all of its words in a name or a
 * role, and the ones it names itself first.
 */
export function listCrew({ crew, groups, pages, archived }: Crew, query: string): Found {
    const words = plain(query).toLowerCase().split(/\s+/).filter(Boolean);
    const chats: Listed[] = [
        ...crew.map((nano) => ({ kind: 'nano' as const, path: `/nanos/${nano.id}`, nano })),
        ...groups.map((group) => ({ kind: 'group' as const, path: `/groups/${group.id}`, group })),
        ...pages.map((page) => ({ kind: 'page' as const, path: `/pages/${page.id}`, page })),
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

export function nameOf(row: Listed): string {
    switch (row.kind) {
        case 'nano':
            return row.nano.name;
        case 'group':
            return row.group.name;
        case 'page':
            return reveal(row.page.title);
    }
}

export function pinnedOf(row: Listed): number | null {
    switch (row.kind) {
        case 'nano':
            return row.nano.pinned;
        case 'group':
            return row.group.pinned;
        case 'page':
            return row.page.pinned;
    }
}

/** Where a row leads. An artifact opens on its own. */
export function addressOf(row: Listed): string {
    return row.kind === 'page' ? `${row.path}/app` : row.path;
}

type Rows = Omit<Crew, 'archived'>;

/** The lists with one row pinned or not, for as long as the server hasn't answered. */
export function withPin({ crew, groups, pages }: Rows, row: Listed, pinned: boolean): Rows {
    // Behind all the others...
    const last = Math.max(0, ...[...crew, ...groups, ...pages].map((one) => one.pinned ?? 0)) + 1;
    const change = <T extends Member | ListedGroup>(all: T[], id: number) =>
        all.map((one) => (one.id === id ? { ...one, pinned: pinned ? last : null } : one));

    switch (row.kind) {
        case 'nano':
            return { crew: change(crew, row.nano.id), groups, pages };
        case 'group':
            return { crew, groups: change(groups, row.group.id), pages };
        // Nothing here pins one, because it isn't in the list until it is...
        case 'page':
            return { crew, groups, pages: pages.filter(({ id }) => id !== row.page.id) };
    }
}

/** The lists with a pinned row right behind another one, or first. */
export function withPlace({ crew, groups, pages }: Rows, path: string, after: string | null): Rows {
    const { chats } = listCrew({ crew, groups, pages, archived: [] }, '');
    const paths = chats.filter((chat) => pinnedOf(chat) !== null).map((chat) => chat.path);
    const others = paths.filter((other) => other !== path);

    // One of them was unpinned meanwhile...
    if (others.length === paths.length || (after !== null && !others.includes(after))) {
        return { crew, groups, pages };
    }

    const order = others.toSpliced(after === null ? 0 : others.indexOf(after) + 1, 0, path);
    const change = <T extends Member | ListedGroup | PinnedPage>(all: T[], kind: string) =>
        all.map((one) =>
            one.pinned === null ? one : { ...one, pinned: order.indexOf(`/${kind}/${one.id}`) + 1 },
        );

    return {
        crew: change(crew, 'nanos'),
        groups: change(groups, 'groups'),
        pages: change(pages, 'pages'),
    };
}

/** How the server gets to know what a pin goes behind. */
export function placeBehind(after: string | null): Record<string, number> {
    const [, kind, id] = after?.split('/') ?? [];

    // `nanos`, `groups` or `pages`...
    return kind ? { [`after_${kind.slice(0, -1)}`]: Number(id) } : {};
}

function place(chat: Listed): number {
    return pinnedOf(chat) ?? Number.MAX_SAFE_INTEGER;
}

function usedAt(row: Listed): number {
    switch (row.kind) {
        case 'nano':
            return Date.parse(row.nano.used_at);
        case 'group':
            return Date.parse(row.group.used_at);
        case 'page':
            return 0;
    }
}

function aboutOf(row: Listed): string {
    switch (row.kind) {
        case 'nano':
            return row.nano.role;
        case 'group':
            return row.group.members.map(({ name }) => name).join(' ');
        case 'page':
            return row.page.nano;
    }
}

/** Without accents, so "zoe" finds Zoë. */
function plain(text: string): string {
    return text.normalize('NFKD').replaceAll(/\p{M}/gu, '');
}
