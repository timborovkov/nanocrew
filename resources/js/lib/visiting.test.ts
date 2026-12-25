import { expect, test } from 'bun:test';

import { visitOptions } from '@/lib/visiting';

test('what loads in the background shows no bar', () => {
    expect(visitOptions('/nanos/1', { async: true, showProgress: false }).showProgress).toBe(false);
    expect(visitOptions('/nanos/1', { showProgress: true }).showProgress).toBe(true);
    expect(visitOptions('/nanos/2', { method: 'post' }).showProgress).toBe(true);
});
