import { expect, test } from 'bun:test';

import { opensPage, visitOptions } from '@/lib/visiting';

test('what loads in the background shows no bar', () => {
    expect(visitOptions('/nanos/1', { async: true, showProgress: false }).showProgress).toBe(false);
    expect(visitOptions('/nanos/1', { showProgress: true }).showProgress).toBe(true);
    expect(visitOptions('/nanos/2', { method: 'post' }).showProgress).toBe(true);
});

test('only going somewhere opens a page, not what a page reads again', () => {
    const visit = { method: 'get', async: false, prefetch: false, only: [], except: [] };
    const opens = (other: object) => opensPage({ ...visit, ...other } as never);

    expect(opens({})).toBe(true);
    expect(
        [{ method: 'post' }, { async: true }, { prefetch: true }, { only: ['crew'] }].some(opens),
    ).toBe(false);
});
