import { expect, test } from 'bun:test';

import { NO_FILTER, byDay, detailsOf, folded, queryOf } from './activity-log';
import type { LogEntry } from './activity-log';

const entry = (id: number, change: Partial<LogEntry> = {}): LogEntry => ({
    id,
    at: '2027-02-03T12:00:00Z',
    run: 7,
    text: 'Otto ran a command',
    things: [],
    site: null,
    detail: null,
    decision: 'Needed no yes',
    refused: false,
    chat: '/nanos/1',
    ...change,
});

test('puts the same thing of one run into one line', () => {
    const entries = [
        entry(9),
        entry(8),
        entry(7, { decision: 'Its person said yes' }),
        entry(6, { run: 6 }),
        entry(5, { run: 6, text: 'Otto wrote a file' }),
    ];

    expect(folded(entries).map((fold) => fold.map(({ id }) => id))).toEqual([
        [9, 8],
        [7],
        [6],
        [5],
    ]);
});

test('never puts together what people did themselves', () => {
    const text = 'Mara logged in';

    expect(folded([entry(2, { run: null, text }), entry(1, { run: null, text })])).toHaveLength(2);
});

test('starts a new part for each day', () => {
    const days = byDay([entry(2), entry(1, { at: '2027-02-01T12:00:00Z' })]);

    expect(days.map(({ folds }) => folds.length)).toEqual([1, 1]);
});

test('says what is beside a line', () => {
    expect(detailsOf(entry(1, { things: ['Tea'], site: 'example.com' }))).toEqual([
        'Tea',
        'example.com',
    ]);
});

test('leaves out of the address what nobody chose', () => {
    expect(queryOf('space', { ...NO_FILTER, nano: 3 })).toEqual({ view: 'space', nano: 3 });
    expect(queryOf('mine', NO_FILTER, 12)).toEqual({ view: 'mine', before: 12 });
});
