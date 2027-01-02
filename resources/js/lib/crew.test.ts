import { expect, test } from 'bun:test';

import { hasMany, listCrew, nameOf, placeBehind, withPin, withPlace } from '@/lib/crew';
import type { Crew } from '@/lib/crew';
import type { Archived, ListedGroup, Member } from '@/lib/types';

const look = { color: '#336699', glyph: 1, picture: null };
const nano = (id: number, name: string, role = '', pinned: number | null = null): Member => ({
    ...look,
    id,
    name,
    role,
    status: 'ready',
    preview: 'Ledger said hello',
    at: null,
    used_at: '2026-12-26T09:00:00Z',
    pinned,
    unread: false,
    chats: [],
});
const group = (
    id: number,
    name: string,
    members: Member[],
    pinned: number | null = null,
): ListedGroup => ({
    id,
    name,
    members,
    working: false,
    status: 'ready',
    preview: '',
    at: null,
    used_at: '2026-12-26T09:00:00Z',
    pinned,
    unread: false,
});

const scout = nano(1, 'Scout', 'Finds suppliers');
const zoe = nano(2, 'Zoë', 'Books and taxes', 8);
const ledger = nano(3, 'Ledger', 'Bookkeeper');
const old: Archived = { ...look, id: 4, name: 'Old Ledger' };
const home: Crew = {
    crew: [scout, zoe, ledger],
    // The same number as a nano, because they're counted apart...
    groups: [group(1, 'Gift box', [scout, ledger], 5), group(2, 'Taxes', [zoe])],
    archived: [old],
};
const names = (query: string, crew: Crew = home) => listCrew(crew, query).chats.map(nameOf);

test('what is pinned comes first, in its order', () => {
    expect(names('')).toEqual(['Gift box', 'Zoë', 'Scout', 'Ledger', 'Taxes']);
    expect(listCrew(home, ' ').archived).toEqual([old]);
});

test('the one used last is on top of those that aren’t pinned, nanos and groups alike', () => {
    const used = <T extends Member | ListedGroup>(one: T, time: string): T => ({
        ...one,
        used_at: `2026-12-26T${time}:00Z`,
    });
    const crew: Crew = {
        // A pinned one stays in its place, however long ago it was used...
        crew: [used(scout, '11:47'), used(zoe, '04:12'), used(ledger, '13:59')],
        groups: [used(group(2, 'Taxes', [zoe]), '13:16')],
        archived: [],
    };

    expect(names('', crew)).toEqual(['Zoë', 'Ledger', 'Taxes', 'Scout']);
});

test('a search looks at names, roles and who is in a group, with every word', () => {
    expect(names('zoe')).toEqual(['Zoë', 'Taxes']);
    expect(names('SUPPLIERS scout')).toEqual(['Scout']);
    expect(names('scout taxes')).toEqual([]);
    expect(names('hello')).toEqual([]);
});

test('what has the name itself comes before what only mentions it, also before a pinned one', () => {
    expect(names('ledger')).toEqual(['Ledger', 'Gift box']);
    expect(names('taxes')).toEqual(['Taxes', 'Zoë']);
    expect(listCrew(home, 'ledger').archived).toEqual([old]);
    expect(listCrew(home, 'scout').archived).toEqual([]);
});

test('a new pin goes behind the others, and only for that chat', () => {
    const [, , , first] = listCrew(home, '').chats;

    if (!first) {
        throw new Error('There’s no such chat.');
    }

    const pinned = { ...home, ...withPin(home, first, true) };
    expect(names('', pinned)).toEqual(['Gift box', 'Zoë', 'Ledger', 'Scout', 'Taxes']);

    const without = { ...home, ...withPin(pinned, first, false) };
    expect(names('', without)).toEqual(names(''));
});

test('a pin moves behind another one or first, and nothing else does', () => {
    const [group, nano, unpinned] = listCrew(home, '').chats.map(({ path }) => path);

    if (!group || !nano || !unpinned) {
        throw new Error('There are too few chats.');
    }

    const move = (path: string, after: string | null) =>
        names('', { ...home, ...withPlace(home, path, after) });

    expect(move(nano, null)).toEqual(['Zoë', 'Gift box', 'Scout', 'Ledger', 'Taxes']);
    expect(move(group, nano)).toEqual(['Zoë', 'Gift box', 'Scout', 'Ledger', 'Taxes']);
    expect(move(unpinned, null)).toEqual(names(''));
    expect(move(group, unpinned)).toEqual(names(''));
});

test('the server hears what a pin goes behind', () => {
    expect(placeBehind('/nanos/3')).toEqual({ after_nano: 3 });
    expect(placeBehind('/groups/3')).toEqual({ after_group: 3 });
    expect(placeBehind(null)).toEqual({});
});

test('a few chats need no search, and archived ones count', () => {
    expect(hasMany(home)).toBe(true);
    expect(hasMany({ ...home, archived: [] })).toBe(false);
});
