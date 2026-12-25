import { afterEach, expect, spyOn, test } from 'bun:test';

import { canReach, checkConnection } from '@/lib/online';

const request = spyOn(globalThis, 'fetch');
const answers = (answer: () => Promise<Response>) =>
    request.mockImplementation(Object.assign(answer, { preconnect: () => undefined }));

afterEach(() => request.mockReset());

test('only a request that fails means there is no connection', async () => {
    answers(() => Promise.resolve(new Response('')));
    await checkConnection();
    expect(canReach()).toBe(true);

    answers(() => Promise.reject(new TypeError('Failed to fetch')));
    await checkConnection();
    expect(canReach()).toBe(false);

    // A proxy without the server behind it...
    answers(() => Promise.resolve(new Response('', { status: 502 })));
    await checkConnection();
    expect(canReach()).toBe(false);

    answers(() => Promise.resolve(new Response('')));
    await checkConnection();
    expect(canReach()).toBe(true);
});
