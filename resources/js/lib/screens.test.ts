import { expect, test } from 'bun:test';

import {
    canBePulled,
    closesSheet,
    goesAway,
    isOverList,
    openedFromList,
    staysOpen,
    tabOf,
} from '@/lib/screens';

test('a chat covers the places of the app, and what is within them does not', () => {
    expect(
        ['/', '/spaces/3/tasks', '/approvals', '/settings', '/settings/general'].map(tabOf),
    ).toEqual(['chats', 'tasks', 'approvals', 'you', 'you']);
    expect(['/nanos/1', '/groups/new', '/pages/2', '/settingsish'].map(tabOf)).toEqual(
        Array.from({ length: 4 }, () => undefined),
    );
});

test('what is opened from the list lies on top of it', () => {
    expect(
        ['/nanos/1', '/groups/2', '/chats/3', '/nanos/new', '/import', '/search'].every(isOverList),
    ).toBe(true);
    // They lead back to a chat, or somewhere else...
    expect(['/', '/pages/1', '/nanos/1/export', '/approvals'].some(isOverList)).toBe(false);
});

test('a finger pulls a chat away, but never a form', () => {
    expect(['/nanos/1', '/groups/2', '/chats/3'].every(canBePulled)).toBe(true);
    expect(['/nanos/new', '/groups/new', '/import', '/'].some(canBePulled)).toBe(false);
});

test('going back only leads to the list if it was there right before', () => {
    const list = { path: '/', index: 4 };
    const chat = { path: '/nanos/1', index: 5 };
    const other = { path: '/nanos/2', index: 6 };

    expect(openedFromList(undefined, list, chat)).toBe(5);
    expect(openedFromList(5, chat, other)).toBe(5);
    // Back at the first chat, the list is still right before it...
    expect(openedFromList(5, other, chat)).toBe(5);
    // Its place was taken by a chat that was opened from another page...
    expect(openedFromList(5, { path: '/approvals', index: 4 }, chat)).toBeUndefined();
    // A chat that someone goes back to wasn't opened from the list they come from...
    expect(openedFromList(undefined, { path: '/', index: 6 }, chat)).toBeUndefined();
    expect(openedFromList(undefined, { path: '/', index: undefined }, chat)).toBeUndefined();
});

test('a page goes away when it is pulled far or fast, unless the finger turns back', () => {
    expect(goesAway(200, 390, 0)).toBe(true);
    expect(goesAway(60, 390, 0.6)).toBe(true);
    expect(goesAway(100, 390, 0.1)).toBe(false);
    expect(goesAway(300, 390, -0.5)).toBe(false);
});

test('a row stays open and a sheet closes in the same way', () => {
    expect([staysOpen(100, 168, 0), staysOpen(40, 168, 0), staysOpen(150, 168, -0.6)]).toEqual([
        true,
        false,
        false,
    ]);
    expect([closesSheet(120, 0), closesSheet(40, 0.6), closesSheet(10, 0.9)]).toEqual([
        true,
        true,
        false,
    ]);
});
