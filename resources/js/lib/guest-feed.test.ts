import { afterEach, beforeEach, expect, spyOn, test } from 'bun:test';

import { router } from '@inertiajs/react';

import { lookAgain } from '@/lib/guest-feed';

const visit = spyOn(router, 'visit');
const before = globalThis.window;

beforeEach(() => {
    visit.mockImplementation(() => undefined);
    Object.assign(globalThis, {
        window: { location: { pathname: '/guest/3', search: '?revision=2' } },
    });
});

afterEach(() => {
    visit.mockReset();
    Object.assign(globalThis, { window: before });
});

test('a guest stays where they are while their page is read again', () => {
    lookAgain();

    const [address, options] = visit.mock.calls[0] ?? [];
    expect(address).toBe('/guest/3?revision=2');
    expect(options).toMatchObject({ preserveState: true, preserveScroll: true });
});

test('a server that is away for a moment shows nothing, and no access does', () => {
    lookAgain();

    const options = visit.mock.calls[0]?.[1];
    const answer = (status: number) =>
        options?.onHttpException?.({ status, data: '', headers: {} });
    expect(answer(502)).toBe(false);
    expect(answer(404)).toBe(true);
    expect(options?.onNetworkError?.(new Error('offline'))).toBe(false);
});
