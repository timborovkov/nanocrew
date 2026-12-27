import { expect, test } from 'bun:test';

import { createReloader, untouchedBy } from '@/lib/feed';
import { watchTyping } from '@/lib/typing';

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

test('waits for someone who types, and then loads all of it at once', async () => {
    const page = new EventTarget();
    let loads = 0;
    const reloader = createReloader(
        () => ({}),
        () => {
            loads += 1;
        },
    );

    watchTyping(page);
    page.dispatchEvent(new Event('input'));
    reloader.request();
    await pause();
    reloader.request();
    expect(loads).toBe(0);

    await Bun.sleep(400);
    expect(loads).toBe(1);
});

test('what waits for someone who types can be stopped', async () => {
    const page = new EventTarget();
    let loads = 0;
    const reloader = createReloader(
        () => ({}),
        () => {
            loads += 1;
        },
    );

    watchTyping(page);
    page.dispatchEvent(new Event('input'));
    reloader.request();
    await pause();
    reloader.stop();
    await Bun.sleep(400);

    expect(loads).toBe(0);
});

test("a nano's work leaves alone what's only about another one", () => {
    const untouched = untouchedBy({ type: 'changed', nano_id: 7 }, '/nanos/12');

    expect(untouched.has('memories')).toBe(true);
    expect(untouched.has('passkeys')).toBe(true);
    // It may have been asked something, and the sidebar shows every nano...
    expect(untouched.has('chat')).toBe(false);
    expect(untouched.has('crew')).toBe(false);
});

test("a nano's work changes its own page, and any page that may show it", () => {
    const event = { type: 'changed', nano_id: 12 } as const;

    for (const path of ['/nanos/12', '/pages/3', '/nanos/new']) {
        expect(untouchedBy(event, path).has('nano')).toBe(false);
        expect(untouchedBy(event, path).has('passkeys')).toBe(true);
    }
});

test('anything else may have changed everything', () => {
    expect(untouchedBy({ type: 'shared_changed' }, '/nanos/12').size).toBe(0);
    expect(untouchedBy({ type: 'connected' }, '/nanos/12').size).toBe(0);
});
