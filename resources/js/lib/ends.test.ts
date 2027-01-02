import { expect, test } from 'bun:test';

import { endText, today, typedDay } from '@/lib/ends';

const now = new Date(2027, 0, 5, 20);
const end = (on: string) => ({ on, typed: false, soon: false });

test('says when a key ends, on the day it was given', () => {
    expect(endText(end('2027-01-09'), undefined, now)).toMatch(/^Ends on .*9/);
    expect(endText(end('2027-01-05'), undefined, now)).toMatch(/^Ends on .*5/);
    expect(endText(end('2027-01-04'), undefined, now)).toMatch(/^Was to end on .*4/);
    expect(endText(end('2027-01-09'), 'Its key', now)).toMatch(/^Its key ends on /);
    expect(endText(end('2027-01-04'), 'Its key', now)).toMatch(/^Its key was to end on /);
});

test('names the year only if it is another one', () => {
    expect(endText(end('2027-03-01'), undefined, now)).not.toContain('2027');
    expect(endText(end('2028-03-01'), undefined, now)).toContain('2028');
});

test('fills in a typed day only as long as it can be saved again', () => {
    const typed = (on: string) => typedDay({ ...end(on), typed: true }, now);

    expect(typed('2027-01-05')).toBe('2027-01-05');
    expect(typed('2027-01-04')).toBe('');
    expect(typedDay(end('2027-01-09'), now)).toBe('');
    expect(typedDay(null, now)).toBe('');
});

test('today is the day where they are', () => {
    expect(today(now)).toBe('2027-01-05');
});
