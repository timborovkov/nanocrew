import { describe, expect, test } from 'bun:test';

import {
    askedFor,
    chatOf,
    countText,
    hasMoved,
    isTooSoon,
    nextTo,
    placeOf,
} from '@/lib/approval-queue';
import type { Approval } from '@/lib/approval-queue';

const approval = (messageId: number, change: Partial<Approval> = {}): Approval => ({
    nano: { id: 3, name: 'Ada', color: '#3aa58c', glyph: 1, picture: null, is_shared: false },
    card: { message_id: messageId, person: null, questions: [], offer: null, errand: null },
    held: 0,
    said: '',
    place: null,
    space: null,
    routine: null,
    guest: null,
    since: '2026-12-26T08:00:00Z',
    ...change,
});

test('says where something was asked, unless that’s plain', () => {
    expect(placeOf(approval(1))).toBe('');
    expect(
        placeOf(
            approval(1, {
                place: { href: '/groups/7', name: 'Launch' },
                routine: 'Weekly report',
                space: 'Halden Coffee',
            }),
        ),
    ).toBe('in Launch · for the routine “Weekly report” · Halden Coffee');
});

test('leads to the chat it was asked in', () => {
    expect(chatOf(approval(1))).toBe('/nanos/3');
    expect(chatOf(approval(1, { place: { href: '/groups/7', name: 'Launch' } }))).toBe('/groups/7');
});

test('counts what waits', () => {
    expect([[], [approval(1)], [approval(1), approval(2)]].map(countText)).toEqual([
        '',
        '1 waits for you',
        '2 wait for you',
    ]);
});

test('finds the card a link is about', () => {
    expect(askedFor('/approvals?card=12')).toBe(12);
    expect(askedFor('/approvals')).toBeUndefined();
    expect(askedFor('/approvals?card=')).toBeUndefined();
    expect(askedFor('/approvals?card=x1')).toBeUndefined();
});

test('goes on with the card that takes the place of one that’s gone', () => {
    const all = [approval(1), approval(2), approval(3)];

    expect(nextTo(all, 1)).toBe(2);
    expect(nextTo(all, 3)).toBe(2);
    expect(nextTo([approval(1)], 1)).toBeUndefined();
    expect(nextTo(all, 9)).toBeUndefined();
});

describe('a click on a card that just moved', () => {
    test('one that comes back above, or goes to the end, moves the others', () => {
        expect(hasMoved([2, 3], [1, 2, 3])).toBe(true);
        expect(hasMoved([1, 2, 3], [2, 3, 1])).toBe(true);
        expect(hasMoved([1, 3], [1, 2, 3])).toBe(true);
    });

    test('so does one that goes away above, and nothing below', () => {
        expect(hasMoved([1, 2, 3], [2, 3])).toBe(true);
        expect(hasMoved([1, 2, 3], [1, 3])).toBe(true);
        expect(hasMoved([1, 2, 3], [1, 2])).toBe(false);
        expect(hasMoved([1, 2], [1, 2, 3])).toBe(false);
        expect(hasMoved([1], [])).toBe(false);
    });

    test('doesn’t count right after, except by keyboard', () => {
        expect(isTooSoon({ detail: 2, timeStamp: 1200 }, 1000)).toBe(true);
        expect(isTooSoon({ detail: 1, timeStamp: 1600 }, 1000)).toBe(false);
        expect(isTooSoon({ detail: 0, timeStamp: 1001 }, 1000)).toBe(false);
        expect(isTooSoon({ detail: 1, timeStamp: 5 }, -Infinity)).toBe(false);
    });
});
