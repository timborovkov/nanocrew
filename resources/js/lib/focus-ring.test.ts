import { expect, test } from 'bun:test';

import { watchPointing } from '@/lib/focus-ring';

/** As much of a page as it takes. */
function page() {
    const events = new EventTarget();
    const dataset: DOMStringMap = {};
    const fake = Object.assign(events, { documentElement: { dataset } });

    watchPointing(fake as unknown as Document);

    return {
        points: () => 'points' in dataset,
        click: () => events.dispatchEvent(new Event('pointerdown')),
        press: (key: string) => events.dispatchEvent(Object.assign(new Event('keydown'), { key })),
    };
}

test('a ring goes with a click and comes back with the keyboard', () => {
    globalThis.Element ??= class {} as typeof Element;
    const { points, click, press } = page();

    expect(points()).toBe(false);

    click();
    press('a');
    press('Escape');
    press('Enter');
    expect(points()).toBe(true);

    press('Tab');
    expect(points()).toBe(false);

    click();
    press('ArrowDown');
    expect(points()).toBe(false);
});
