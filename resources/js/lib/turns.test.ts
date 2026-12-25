import { expect, test } from 'bun:test';

import { followTurns } from '@/lib/turns';

/** What it says for a loudness every tenth of a second, with when it said so. */
function follow(levels: number[]): [string, number][] {
    const turns = followTurns();

    return levels.flatMap((level, index) => {
        const step = turns.hear(level, index * 100);

        return step ? [[step, index] as [string, number]] : [];
    });
}

const times = (count: number, level: number) => Array.from({ length: count }, () => level);

test('someone speaks, pauses for a moment, goes on and is done', () => {
    const steps = follow([
        ...times(5, 0.002),
        ...times(10, 0.1),
        ...times(8, 0.002),
        ...times(10, 0.1),
        ...times(20, 0.002),
    ]);

    expect(steps).toEqual([
        ['begins', 7],
        ['over', 46],
    ]);
});

test('a knock and a quiet room are nothing', () => {
    expect(follow([...times(5, 0.002), 0.4, 0.4, ...times(30, 0.005)])).toEqual([]);
});

test('a fan that starts is the room before long', () => {
    const steps = follow([...times(5, 0.002), ...times(60, 0.03), ...times(10, 0.2)]);

    expect(steps.map(([step]) => step)).toEqual(['begins', 'over', 'begins']);
});
