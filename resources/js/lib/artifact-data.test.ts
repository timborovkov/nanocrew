import { describe, expect, spyOn, test } from 'bun:test';

import { router } from '@inertiajs/react';

import { amountOf, createSaves, holdSaves, PROBLEMS, putAsGuest } from '@/lib/artifact-data';
import type { ArtifactData, Save } from '@/lib/artifact-data';

const save = (id: number, key: string, more: Partial<Save> = {}): Save => ({
    id,
    scope: 'mine',
    key,
    value: '1',
    ...more,
});

/** A queue whose server refuses some keys, or everything. */
function start(
    refuse: (keys: string[]) => 'Conflict' | 'Full' | 'NotSaved' | 'TooOften' | undefined,
) {
    const requests: string[][] = [];
    const answers: string[] = [];
    const problems: (string | undefined)[] = [];
    const data: ArtifactData = { page: 1, shared: {}, mine: {}, as_of: 1 };
    const saves = createSaves(
        1,
        (answer) =>
            answers.push(
                'saved' in answer
                    ? `${answer.saved} ${answer.version}`
                    : `${answer.refused} ${answer.reason}`,
            ),
        (problem) => problems.push(problem),
        {
            send: async (_, sent) => {
                await Promise.resolve();
                const keys = sent.map(({ key }) => key);
                const reason = refuse(keys);
                requests.push(keys);

                if (reason) {
                    return { reason };
                }

                sent.forEach(({ scope, key, value }) => {
                    if (value !== null) {
                        data[scope][key] = { value, version: 7 };
                    }
                });

                return { data };
            },
            load: () => Promise.resolve(data),
            wait: 20,
        },
    );
    const until = async (count: number) => {
        while (answers.length < count) {
            await Bun.sleep(5);
        }
    };

    return { ...saves, until, requests, answers, problems, data };
}

describe('saving what an artifact asks for', () => {
    test('sends what came meanwhile together, each key and part apart', async () => {
        const queue = start(() => undefined);
        const shared = { scope: 'shared', version: 0 } as const;
        queue.add(save(1, 'a', shared));
        queue.add(save(2, 'a', shared));
        queue.add(save(3, 'b', shared));
        queue.add(save(4, 'b'));
        queue.leave();
        await queue.until(4);

        expect(queue.requests).toEqual([['a'], ['a', 'b'], ['b']]);
        expect(queue.answers).toEqual(['1 7', '2 7', '3 7', '4 7']);
    });

    test('only sends the newest of someone’s own that waits, also as they leave', async () => {
        const queue = start(() => undefined);
        ['"d"', '"dr"', '"draft"'].forEach((value, id) => queue.add(save(id, 'a', { value })));
        queue.leave();
        await queue.until(3);

        expect(queue.requests).toEqual([['a']]);
        expect(queue.data.mine.a?.value).toBe('"draft"');
        expect(queue.answers).toEqual(['0 7', '1 7', '2 7']);
    });

    test('leaves out only what is refused', async () => {
        const queue = start((keys) => (keys.includes('c') ? 'Conflict' : undefined));
        ['a', 'b', 'c', 'd'].forEach((key, index) => queue.add(save(index, key)));
        queue.leave();
        await queue.until(4);

        expect(queue.requests).toEqual([
            ['a', 'b', 'c', 'd'],
            ['a', 'b'],
            ['c', 'd'],
            ['c'],
            ['d'],
        ]);
        expect(queue.answers).toEqual(['0 7', '1 7', '2 Conflict', '3 7']);
        // The artifact knows what to do about that one...
        expect(queue.problems.every((problem) => problem === undefined)).toBe(true);
    });

    test('takes its time after a few requests, until someone goes on', async () => {
        const queue = start(() => undefined);
        const before = performance.now();
        // One key never goes twice in a request...
        for (let id = 1; id <= 20; id += 1) {
            queue.add(save(id, 'a', { scope: 'shared', version: 0 }));
        }
        await queue.until(10);
        expect(performance.now() - before).toBeLessThan(300);
        await queue.until(11);
        expect(performance.now() - before).toBeGreaterThan(300);

        const leaving = performance.now();
        queue.leave();
        await queue.until(20);
        expect(performance.now() - leaving).toBeLessThan(300);
    });

    test('says so when the server was not there, without trying each alone', async () => {
        const queue = start(() => 'NotSaved');
        ['a', 'b'].forEach((key, index) => queue.add(save(index, key)));
        queue.leave();
        await queue.until(2);

        expect(queue.requests).toEqual([['a', 'b']]);
        expect(queue.answers).toEqual(['0 NotSaved', '1 NotSaved']);
        expect(queue.problems.at(-1)).toContain('Check your connection');
    });

    test('has no version to go on from if someone wrote over it already', async () => {
        const queue = start(() => undefined);
        Object.defineProperty(queue.data.shared, 'a', {
            get: () => ({ value: '"theirs"', version: 9 }),
            set: () => undefined,
        });
        queue.add(save(1, 'a', { scope: 'shared', version: 0 }));
        await queue.until(1);
        expect(queue.answers).toEqual(['1 undefined']);
    });

    test('stops taking more from one that never stops', () => {
        const queue = start(() => undefined);
        for (let id = 0; id <= 1001; id += 1) {
            queue.add(save(id, `${id}`));
        }
        expect(queue.answers).toContain('1001 TooOften');
        queue.leave();
    });

    test('says what is there now when someone else was first', async () => {
        const heard: unknown[] = [];
        const now: ArtifactData = {
            page: 1,
            shared: { a: { value: '2', version: 9 } },
            mine: {},
            as_of: 2,
        };
        const queue = createSaves(
            1,
            (answer) => heard.push(answer),
            () => undefined,
            {
                send: () => Promise.resolve({ reason: 'Conflict' }),
                load: () => Promise.resolve(now),
            },
        );
        queue.add(save(1, 'a', { scope: 'shared', version: 1 }));
        await Bun.sleep(5);
        expect(heard).toEqual([{ refused: 1, reason: 'Conflict', data: now }]);
        queue.leave();
    });

    test('keeps trying for an artifact that goes on as if it were saved, and says so until then', async () => {
        let isAway = true;
        const queue = start((keys) => (isAway && keys.includes('draft') ? 'NotSaved' : undefined));
        queue.add(save(1, 'draft', { isKept: true }));
        await Bun.sleep(5);
        expect(queue.answers).toEqual([]);
        expect(queue.problems.at(-1)).toBe(PROBLEMS.NotSaved);

        // Another one that works doesn't mean that this one did...
        queue.add(save(2, 'other', { scope: 'shared', version: 0 }));
        await queue.until(1);
        expect(queue.answers).toEqual(['2 7']);
        expect(queue.problems.at(-1)).toBe(PROBLEMS.NotSaved);

        isAway = false;
        await queue.until(2);
        await Bun.sleep(0);
        expect(queue.answers).toEqual(['2 7', '1 7']);
        expect(queue.problems.at(-1)).toBeUndefined();
    });

    test('forgets what an artifact heard of once something else is saved', async () => {
        const queue = start((keys) => (keys.includes('large') ? 'Full' : undefined));
        queue.add(save(1, 'large'));
        queue.add(save(2, 'small'));
        await queue.until(2);
        await Bun.sleep(0);
        // Not by what went along with it...
        expect(queue.problems.at(-1)).toBe(PROBLEMS.Full);

        queue.add(save(3, 'small'));
        await queue.until(3);
        await Bun.sleep(0);
        expect(queue.problems.at(-1)).toBeUndefined();
    });

    test('waits when the server says it is too often, and loses nothing', async () => {
        let refusals = 2;
        const queue = start(() => (refusals-- > 0 ? 'TooOften' : undefined));
        queue.add(save(1, 'a'));
        await queue.until(1);
        expect(queue.requests).toHaveLength(3);
        expect(queue.answers).toEqual(['1 7']);
        expect(queue.problems).toEqual([undefined]);
    });
});

describe('deleting what an artifact remembers', () => {
    test('waits for what is on its way, and drops only what still wanted to go there', async () => {
        const queue = start(() => undefined);
        queue.add(save(1, 'a'));
        await queue.until(1);
        queue.add(save(2, 'a'));
        queue.add(save(3, 'votes', { scope: 'shared', version: 0 }));

        const held = await holdSaves(1);
        const before = queue.requests.length;
        await Bun.sleep(5);
        expect(queue.requests).toHaveLength(before);

        held.forget('mine');
        held.release();
        queue.add(save(4, 'a'));
        await queue.until(3);
        expect(queue.requests.slice(before).flat()).toEqual(['votes']);
        expect(queue.answers).toContain('4 NotSaved');
        queue.leave();
    });

    test('goes on as before if it could not be deleted', async () => {
        const queue = start(() => undefined);
        const held = await holdSaves(1);
        queue.add(save(1, 'a'));
        await Bun.sleep(5);
        expect(queue.requests).toEqual([]);
        held.release();
        await queue.until(1);
        expect(queue.answers).toEqual(['1 7']);
        queue.leave();
    });
});

test('says how much there is', () => {
    expect(amountOf({})).toBe('Nothing yet');
    expect(amountOf({ a: { value: '"é"', version: 1 } })).toBe('1 entry, 5 B');
    expect(amountOf({ a: { value: '1', version: 1 }, b: { value: '2', version: 1 } })).toBe(
        '2 entries, 4 B',
    );
});

test('a guest saves at an address of their own, which says nothing of who they are', () => {
    const put = spyOn(router, 'put').mockImplementation(() => undefined);

    try {
        void putAsGuest(3, [{ ...save(1, 'votes'), scope: 'shared', version: 2 }]);

        const [address, sent] = put.mock.calls[0] ?? [];
        expect(address).toBe('/guest/3/data');
        expect(sent).toEqual({
            scope: 'shared',
            changes: [{ key: 'votes', value: '1', version: 2 }],
        });
    } finally {
        put.mockRestore();
    }
});
