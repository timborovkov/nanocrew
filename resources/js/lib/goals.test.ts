import { expect, test } from 'bun:test';

import { goalFacts, goalStatus } from '@/lib/goals';
import type { Goal } from '@/lib/types';

const NOW = new Date(2026, 4, 4, 12, 0);

const goal = (changes: Partial<Goal> = {}): Goal => ({
    id: 1,
    text: 'Find a cheaper host',
    status: 'active',
    note: null,
    wakes_at: null,
    created_at: new Date(2026, 4, 4, 9, 30).toISOString(),
    cost: null,
    ...changes,
});

test('says what it does right now', () => {
    expect(goalStatus(goal(), NOW)).toBe('Working on it');
    expect(goalStatus(goal({ status: 'paused' }), NOW)).toBe('Paused');
    expect(goalStatus(goal({ status: 'needs_you', note: 'Which plan?' }), NOW)).toBe('Which plan?');
});

test('says when it goes on, and why it waits', () => {
    const at = (day: number, note: string | null = 'The build') =>
        goalStatus(goal({ note, wakes_at: new Date(2026, 4, day, 14, 5).toISOString() }), NOW);

    expect(at(4)).toMatch(/^Goes on at .*05.*\. The build$/);
    expect(at(6)).toMatch(/^Goes on .*6.*05/);
    expect(at(4, null)).not.toContain('.  ');
    // Its time has come, and it's about to go on...
    expect(at(3)).toBe('Working on it');
});

test('says what it cost only if that is known', () => {
    expect(goalFacts(goal(), NOW)).not.toContain('used');
    expect(goalFacts(goal({ cost: 1.5 }), NOW)).toEndWith('$1.50 used');
});
