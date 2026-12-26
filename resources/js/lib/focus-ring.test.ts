import { expect, test } from 'bun:test';

import { watchPointing } from '@/lib/focus-ring';

/** As much of a page as it takes, with two things that can have the focus. */
function page() {
    const [one, other] = [{ dataset: {} as DOMStringMap }, { dataset: {} as DOMStringMap }];
    const events = new EventTarget();
    const fake = Object.assign(events, { activeElement: one });

    const view = new EventTarget();
    watchPointing(fake as unknown as Document, view);

    return {
        one,
        other,
        /** Whether what has the focus shows no ring. */
        points: () => 'pointed' in fake.activeElement.dataset,
        focus: (element: typeof one) => {
            const event = new Event('focusin');

            fake.activeElement = element;
            Object.defineProperty(event, 'target', { value: element });
            events.dispatchEvent(event);
        },
        click: (pointerType = 'mouse') =>
            events.dispatchEvent(Object.assign(new Event('pointerdown'), { pointerType })),
        leave: () => view.dispatchEvent(new Event('blur')),
        press: (key: string) => events.dispatchEvent(Object.assign(new Event('keydown'), { key })),
    };
}

globalThis.Element ??= class {} as typeof Element;

test('a ring goes with a click and comes back with the keyboard', () => {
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

test('what gets the focus later goes by how someone moves then', () => {
    const { one, other, points, focus, click, press } = page();

    click();
    focus(other);
    expect(points()).toBe(true);

    // The first still has its note, until it gets the focus again...
    press('Tab');
    focus(one);
    expect(points()).toBe(false);
});
