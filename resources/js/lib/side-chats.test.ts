import { expect, test } from 'bun:test';

import { chatPath, foldChats, isSideChat, nanoAt, titleOf } from '@/lib/side-chats';
import type { Member, SideChat } from '@/lib/types';

const NOW = Date.parse('2026-05-20T12:00:00Z');

function chat(id: number, more: Partial<SideChat> = {}): SideChat {
    return {
        id,
        title: `Chat ${id}`,
        status: 'ready',
        unread: false,
        is_own: true,
        opened_by: null,
        used_at: '2026-05-20T10:00:00Z',
        ...more,
    };
}

function ids(chats: SideChat[], path = '/') {
    const { shown, folded } = foldChats(chats, path, NOW);

    return [shown.map(({ id }) => id), folded.map(({ id }) => id)];
}

test('three of your own are in sight, and the rest is folded', () => {
    expect(ids([1, 2, 3, 4, 5].map((id) => chat(id)))).toEqual([
        [1, 2, 3],
        [4, 5],
    ]);
});

test('old ones and those of others are folded', () => {
    const old = { used_at: '2026-05-10T10:00:00Z' };
    const others = { is_own: false, opened_by: 'Ben' };

    expect(ids([chat(1), chat(2, old), chat(3, others)])).toEqual([[1], [2, 3]]);
});

test('what has something for you is in sight, whoever opened it', () => {
    const others = { is_own: false, used_at: '2026-01-10T10:00:00Z' };

    expect(
        ids([
            chat(1, { ...others, unread: true }),
            chat(2, { ...others, status: 'waiting' }),
            chat(3, { ...others, status: 'takeover' }),
            chat(4, { ...others, status: 'working' }),
        ]),
    ).toEqual([[1, 2, 3], [4]]);
});

test('the open one never folds away', () => {
    const chats = [1, 2, 3, 4].map((id) => chat(id));

    expect(ids(chats, '/chats/4')).toEqual([[1, 2, 3, 4], []]);
});

test('an empty one is only there while it is open', () => {
    const empty = chat(1, { title: '', used_at: null });

    expect(ids([empty, chat(2)])).toEqual([[2], []]);
    expect(ids([empty, chat(2)], '/chats/1')).toEqual([[1, 2], []]);
    expect(titleOf(empty)).toBe('New chat');
});

test('a chat belongs to its nano', () => {
    const crew = [
        { id: 1, chats: [] as SideChat[] },
        { id: 2, chats: [chat(1)] },
    ] as Member[];

    expect(nanoAt('/chats/1', { crew, archived: [] })?.id).toBe(2);
    expect(nanoAt('/nanos/1', { crew, archived: [] })?.id).toBe(1);
    expect(nanoAt('/chats/9', { crew, archived: [] })).toBeUndefined();
});

test('only the address of a chat is one', () => {
    expect(chatPath({ id: 3 })).toBe('/nanos/3');
    expect(chatPath({ id: 3 }, { id: 7 })).toBe('/chats/7');
    expect(isSideChat('/chats/7')).toBe(true);
    expect(isSideChat('/nanos/7')).toBe(false);
});
