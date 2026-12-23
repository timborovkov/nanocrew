import { expect, test } from 'bun:test';

import { dayHeadings } from '@/lib/days';
import type { Entry } from '@/lib/types';

const clock = (date: Date) => date.toLocaleTimeString([], { hour: 'numeric', minute: '2-digit' });

const said = (key: string, at?: Date): Entry => ({
    kind: 'said',
    key,
    by: 'user',
    text: key,
    trigger: 'message',
    files: [],
    reply_to: null,
    ...(at && { at: at.toISOString() }),
});

test('names each day and its time once, above its first message', () => {
    const now = new Date(2026, 11, 23, 0, 30);
    const headings = dayHeadings(
        [
            said('old', new Date(2025, 0, 2, 12)),
            said('week', new Date(2026, 11, 20, 12)),
            said('late', new Date(2026, 11, 22, 23, 59)),
            said('early', new Date(2026, 11, 23, 0, 1)),
            said('same', new Date(2026, 11, 23, 0, 2)),
            said('draft'),
        ],
        now,
    );

    expect([...headings.keys()]).toEqual(['old', 'week', 'late', 'early']);
    expect(headings.get('old')).toContain('2025');
    expect(headings.get('week')).toBe(
        `${new Date(2026, 11, 20).toLocaleDateString([], { weekday: 'long' })} ${clock(new Date(2026, 11, 20, 12))}`,
    );
    expect(headings.get('late')).toBe(`Yesterday ${clock(new Date(2026, 11, 22, 23, 59))}`);
    expect(headings.get('early')).toBe(`Today ${clock(new Date(2026, 11, 23, 0, 1))}`);
});
