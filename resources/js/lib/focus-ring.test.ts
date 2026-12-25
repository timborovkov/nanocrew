import { expect, test } from 'bun:test';

import { watchPointing } from '@/lib/focus-ring';

/** As much of a page as it takes. */
function page() {
    const events = new EventTarget();
    const dataset: DOMStringMap = {};
    const fake = Object.assign(events, { documentElement: { dataset } });

    const view = new EventTarget();
    watchPointing(fake as unknown as Document, view);

    return {
        points: () => 'points' in dataset,
        click: (pointerType = 'mouse') =>
            events.dispatchEvent(Object.assign(new Event('pointerdown'), { pointerType })),
        leave: () => view.dispatchEvent(new Event('blur')),
        press: (key: string) => events.dispatchEvent(Object.assign(new Event('keydown'), { key })),
    };
}

test('a ring goes with a click and comes back with the keyboard', () => {
    globalThis.Element ??= class {} as typeof Element;
    const { points, click, press, leave } = page();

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

    click('');
    expect(points()).toBe(false);

    click('touch');
    leave();
    expect(points()).toBe(false);
});
