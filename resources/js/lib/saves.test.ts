import { expect, test } from 'bun:test';

import { NOT_SAVED, inTurn, orSay } from '@/lib/saves';

test('a save waits for the one before it, even if that broke', async () => {
    const log: string[] = [];
    let finish = () => {};

    inTurn((done) => {
        log.push('first');
        finish = done;
    });
    inTurn(() => {
        log.push('second');
        throw new Error('broken');
    });

    await Bun.sleep(1);
    expect(log).toEqual(['first']);

    finish();

    await new Promise<void>((resolve) => {
        inTurn((done) => {
            log.push('third');
            done();
            resolve();
        });
    });
    expect(log).toEqual(['first', 'second', 'third']);
});

test('a save that got no answer says so, instead of only jumping back', () => {
    const said: string[] = [];
    const options = orSay((problem) => said.push(problem));

    // False keeps Inertia from throwing, or showing the server's error page...
    expect(options.onNetworkError()).toBe(false);
    expect(options.onHttpException()).toBe(false);
    expect(said).toEqual([NOT_SAVED, NOT_SAVED]);
});
