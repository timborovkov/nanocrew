import { expect, test } from 'bun:test';

import { whenIdle } from '@/lib/idle';

const turn = () =>
    new Promise((resolve) => {
        setTimeout(resolve, 2);
    });

test('jobs are done one at a time, and never after they are called off', async () => {
    const done: string[] = [];
    let turns = 0;
    const counted = (name: string) => () => done.push(`${name}${turns}`);

    whenIdle(counted('a'));
    whenIdle(counted('b'))();
    whenIdle(counted('c'));

    expect(done).toEqual([]);

    while (done.length < 2 && turns < 200) {
        turns += 1;
        await turn();
    }

    const [first = '', second = ''] = done;

    expect([first[0], second[0]]).toEqual(['a', 'c']);
    // Others got their turn in between...
    expect(first.slice(1)).not.toBe(second.slice(1));
});
