import { expect, test } from 'bun:test';

import { watchTyping, whenQuiet } from '@/lib/typing';

const page = new EventTarget();
const type = () => page.dispatchEvent(new Event('input'));

watchTyping(page);

test('what takes long waits until someone stops typing', async () => {
    let runs = 0;

    type();
    whenQuiet(() => (runs += 1), 300);
    await Bun.sleep(100);
    type();
    await Bun.sleep(100);
    expect(runs).toBe(0);

    await Bun.sleep(500);
    expect(runs).toBe(1);
});

test('it doesn’t wait forever for someone who never stops', async () => {
    let runs = 0;

    type();
    whenQuiet(() => (runs += 1), 60_000, 50);
    await Bun.sleep(300);

    expect(runs).toBe(1);
});

test('what was called off never runs', async () => {
    let runs = 0;

    whenQuiet(() => (runs += 1), 10)();
    await Bun.sleep(100);

    expect(runs).toBe(0);
});
