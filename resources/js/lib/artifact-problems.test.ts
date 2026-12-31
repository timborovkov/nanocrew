import { describe, expect, test } from 'bun:test';

import {
    askToFix,
    createFound,
    createReports,
    headingOf,
    problemsOf,
} from '@/lib/artifact-problems';
import type { Problem } from '@/lib/artifact-problems';

const problem = (says: string, kind: Problem['kind'] = 'script'): Problem => ({ kind, says });

test('each problem counts once, and only the first ones', () => {
    const found = createFound();
    expect(found.add(problem('a'))).toBe(true);
    expect(found.add(problem('a'))).toBe(false);
    expect(found.add(problem('a', 'console'))).toBe(true);

    for (let index = 0; index < 50; index++) {
        found.add(problem(`${index}`));
    }

    expect(found.all()).toHaveLength(20);
    expect(found.all()[0]).toEqual(problem('a'));
});

describe('reports', () => {
    /** Reports to a server that's away this many times. */
    function start(failures = 0) {
        const sent: string[][] = [];
        const reports = createReports(1, 2, {
            send: (page, revision, problems) => {
                expect([page, revision]).toEqual([1, 2]);
                sent.push(problems.map(({ says }) => says));

                return Promise.resolve(sent.length > failures);
            },
            pause: 5,
            wait: 5,
        });

        return { ...reports, sent };
    }

    test('go together when several things go wrong at once', async () => {
        const { add, sent } = start();
        add(problem('a'));
        add(problem('b'));
        expect(sent).toEqual([]);
        await Bun.sleep(40);
        expect(sent).toEqual([['a', 'b']]);
    });

    test('try again if the server is away, but not forever', async () => {
        const once = start(1);
        once.add(problem('a'));
        const never = start(99);
        never.add(problem('a'));
        await Bun.sleep(200);
        expect(once.sent).toEqual([['a'], ['a']]);
        expect(never.sent).toHaveLength(8);
    });

    test('go at once when someone leaves', async () => {
        const { add, leave, sent } = start();
        add(problem('a'));
        leave();
        expect(sent).toEqual([['a']]);
        await Bun.sleep(40);
        expect(sent).toHaveLength(1);
    });

    test('are never more than the server takes, also when an artifact loads again', async () => {
        const { add, sent } = start(1);
        const all = Array.from({ length: 12 }, (_, index) => problem(`${index}`));
        [...all, ...all].forEach(add);
        await Bun.sleep(7);
        [...all, ...Array.from({ length: 30 }, (_, index) => problem(`new ${index}`))].forEach(add);
        await Bun.sleep(60);
        expect(sent[0]).toHaveLength(12);
        expect(sent.every((names) => names.length <= 20)).toBe(true);
        expect(new Set(sent.at(-1)).size).toBe(sent.at(-1)?.length ?? 0);
    });
});

test('only what is of the version on the screen shows', () => {
    const problems = { page: 1, revision: 2, found: [problem('a')] };
    expect(problemsOf({ id: 1, revision: 2 }, 2, problems)).toHaveLength(1);
    expect(problemsOf({ id: 1, revision: 2 }, 1, problems)).toEqual([]);
    expect(problemsOf({ id: 1, revision: 3 }, 3, problems)).toEqual([]);
    expect(problemsOf({ id: 2, revision: 2 }, 2, problems)).toEqual([]);
    expect(problemsOf({ id: 1, revision: 2 }, 2, null)).toEqual([]);
});

test('a problem says what it is, and asking for a fix only names the artifact', () => {
    expect(headingOf(problem('a'))).toBe('Error in a script');
    expect(headingOf(problem('a', 'missing'))).toBe('Didn’t load');
    expect(askToFix(7)).toContain('artifact 7');
});
