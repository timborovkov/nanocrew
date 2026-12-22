import { expect, test } from 'bun:test';

import { inTurn } from '@/lib/saves';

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
