import { describe, expect, test } from 'bun:test';

import { amountOf, createSaves } from '@/lib/artifact-data';
import type { ArtifactData, Save } from '@/lib/artifact-data';

const save = (id: number, key: string, more: Partial<Save> = {}): Save => ({
    id,
    scope: 'mine',
    key,
    value: '1',
    ...more,
});

/** A queue whose server refuses some keys, or everything. */
function start(refuse: (keys: string[]) => 'Conflict' | 'NotSaved' | 'TooOften' | undefined) {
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
        async (_, sent) => {
            await Promise.resolve();
            const keys = sent.map(({ key }) => key);
            const reason = refuse(keys);
            requests.push(keys);

            if (!reason) {
                sent.forEach(({ scope, key, value }) => {
                    if (value !== null) {
                        data[scope][key] = { value, version: 7 };
                    }
                });
            }

            return { reason, data };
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
        queue.add(save(1, 'a'));
        queue.add(save(2, 'a'));
        queue.add(save(3, 'b'));
        queue.add(save(4, 'b', { scope: 'shared', version: 0 }));
        queue.leave();
        await queue.until(4);

        expect(queue.requests).toEqual([['a'], ['a', 'b'], ['b']]);
        expect(queue.answers).toEqual(['1 7', '2 7', '3 7', '4 7']);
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
            queue.add(save(id, 'a'));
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
            queue.add(save(id, 'a'));
        }
        expect(queue.answers).toContain('1001 TooOften');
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
