import { expect, test } from 'bun:test';

import { createReloader } from '@/lib/feed';

const pause = () => new Promise((resolve) => setTimeout(resolve, 120));

test('loads again after it was stopped while waiting', async () => {
    let loads = 0;
    const reloader = createReloader(
        () => ({}),
        () => {
            loads += 1;
        },
    );

    reloader.request();
    reloader.stop();
    await pause();
    expect(loads).toBe(0);

    reloader.request();
    await pause();
    expect(loads).toBe(1);
});
