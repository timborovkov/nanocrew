import { describe, expect, test } from 'bun:test';

import { describeWhen, inMinutes, NEW_WHEN, splitMinutes, switchTo } from '@/lib/schedules';

// Newer browsers put a narrow space before AM and PM...
const words = (when: unknown) => describeWhen(when, 'en-US').replace(/\s/g, ' ');

describe('describeWhen', () => {
    test('says when a routine runs', () => {
        expect(words({ kind: 'daily', time: '08:00' })).toBe('Every day at 8:00 AM');
        expect(words({ kind: 'weekdays', time: '18:30' })).toBe('Weekdays at 6:30 PM');
        expect(words({ kind: 'weekly', weekday: 7, time: '08:00' })).toBe(
            'Every Sunday at 8:00 AM',
        );
        expect(words({ kind: 'hourly', minute: 0 })).toBe('Every hour');
        expect(words({ kind: 'hourly', minute: 15 })).toBe('Every hour, at minute 15');
        expect(words({ kind: 'interval', minutes: 45 })).toBe('Every 45 minutes');
        expect(words({ kind: 'interval', minutes: 60 })).toBe('Every hour');
        expect(words({ kind: 'interval', minutes: 2880 })).toBe('Every 2 days');
        // Macs write "at" between the day and the time...
        expect(words({ kind: 'once', at: '2027-01-09T09:00' })).toMatch(
            /^Once, on Jan 9, 2027(,| at) 9:00 AM$/,
        );
        expect(words({ kind: 'once', in_minutes: 20 })).toBe('Once, in 20 minutes');
    });

    test('hides nothing a model got wrong', () => {
        expect(words({ kind: 'daily', time: 'noon' })).toBe('Every day at noon');
        expect(words({ kind: 'weekly', weekday: 9 })).toBe('Every day 9 at ?');
        expect(words({ kind: 'yearly' })).toBe('When: {"kind":"yearly"}');
        expect(words(undefined)).toBe('When: ?');
    });
});

test('switching to another kind keeps the time and drops the rest', () => {
    const weekly = switchTo('weekly', { ...NEW_WHEN, time: '07:15' });

    expect(weekly).toMatchObject({ kind: 'weekly', weekday: 1, time: '07:15' });
    expect(switchTo('interval', weekly)).toMatchObject({
        minutes: 60,
        time: null,
        weekday: null,
    });
});

test('an interval is shown in the largest unit that fits', () => {
    expect(splitMinutes(90)).toEqual({ amount: 90, unit: 'minutes' });
    expect(splitMinutes(120)).toEqual({ amount: 2, unit: 'hours' });
    expect(splitMinutes(1440)).toEqual({ amount: 1, unit: 'days' });
});

test('an interval survives being split and put together', () => {
    for (const minutes of [5, 60, 90, 120, 1440, 2880]) {
        const { amount, unit } = splitMinutes(minutes);

        expect(inMinutes(amount, unit)).toBe(minutes);
    }
});
