import { expect, test } from 'bun:test';

import {
    addressOf,
    countOf,
    isSearchKey,
    placed,
    searchFor,
    whenOf,
    writerOf,
} from '@/lib/chat-search';
import type { Found, Place } from '@/lib/chat-search';

const found: Found = {
    chat: '/nanos/1',
    key: 'text-7-0',
    by: { kind: 'nano', name: 'Pip' },
    excerpt: [],
    at: '2027-01-01T00:00:00Z',
};
const place: Place = {
    path: '/nanos/1',
    name: 'Pip',
    with: null,
    space: null,
    archived: false,
    faces: [],
    is_group: false,
};
const press = {
    key: 'k',
    code: 'KeyK',
    ctrlKey: true,
    metaKey: false,
    altKey: false,
    shiftKey: false,
    isComposing: false,
    defaultPrevented: false,
};

test('words keep their signs in the address', () => {
    expect(searchFor(' a&b #1 ')).toBe('/search?q=a%26b+%231');
    expect(searchFor('  ')).toBe('/search');
    expect(addressOf(found)).toBe('/nanos/1?around=text-7-0');
});

test('a nano is only named where someone else could have said it', () => {
    expect(writerOf(found, place)).toBeUndefined();
    expect(writerOf(found, { ...place, name: 'Letters', with: 'Pip' })).toBeUndefined();
    expect(writerOf(found, { ...place, is_group: true })).toBe('Pip');
    expect(writerOf({ ...found, by: { kind: 'nano', name: 'Scout' } }, place)).toBe('Scout');
    expect(writerOf({ ...found, by: { kind: 'person', name: 'Pip' } }, place)).toBe('Pip');
    expect(writerOf({ ...found, by: { kind: 'you' } }, place)).toBe('You');
});

test('each piece knows where it begins', () => {
    const excerpt = ['The ', 'plum', ' is a plum'].map((text, index) => ({
        text,
        hit: index === 1,
    }));

    expect(placed({ ...found, excerpt }).map(({ start }) => start)).toEqual([0, 4, 8]);
});

test('what was said long ago has its year', () => {
    const now = new Date('2027-01-02T12:00:00Z');

    expect(whenOf({ ...found, at: '2026-11-20T12:00:00Z' }, now)).not.toContain('2026');
    expect(whenOf({ ...found, at: '2025-11-20T12:00:00Z' }, now)).toContain('2025');
});

test('the count says whether there is more', () => {
    expect(countOf({ found: [], chats: [], more: null })).toBe('No messages found');
    expect(countOf({ found: [found], chats: [], more: null })).toBe('1 message');
    expect(countOf({ found: [found, found], chats: [], more: 100 })).toBe('The newest 2 messages');
});

test('the shortcut leaves the keys that others use alone', () => {
    expect(isSearchKey(press, false)).toBe(true);
    expect(isSearchKey({ ...press, key: 'K' }, false)).toBe(true);
    expect(isSearchKey({ ...press, key: 'j', code: 'KeyJ' }, false)).toBe(false);
    // On a Russian keyboard...
    expect(isSearchKey({ ...press, key: 'л' }, false)).toBe(true);
    expect(isSearchKey(press, true)).toBe(false);
    expect(isSearchKey({ ...press, ctrlKey: false, metaKey: true }, true)).toBe(true);

    for (const other of ['altKey', 'shiftKey', 'metaKey', 'isComposing', 'defaultPrevented']) {
        expect(isSearchKey({ ...press, [other]: true }, false)).toBe(false);
    }
});
