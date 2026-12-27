import { expect, test } from 'bun:test';

import { fewerLeft, leftOf, whenQuiet } from '@/lib/gradually';

test('a long chat starts with its latest lines, and a short one with all', () => {
    expect(leftOf(300)).toBe(270);
    expect(leftOf(30)).toBe(0);
    expect(leftOf(0)).toBe(0);
});

test('the rest follows a few at a time, until none is left', () => {
    const steps = [leftOf(300)];

    while (steps.at(-1)) {
        steps.push(fewerLeft(steps.at(-1) ?? 0));
    }

    const sizes = steps.slice(1).map((left, index) => (steps[index] ?? 0) - left);

    expect(steps.at(-1)).toBe(0);
    expect(Math.max(...sizes)).toBeLessThanOrEqual(10);
});

test('new lines never push out older ones, and the latest stay when there are fewer', () => {
    expect(leftOf(301, 100)).toBe(100);
    expect(leftOf(50, 100)).toBe(20);
    expect(leftOf(10, 100)).toBe(0);
});

test('more only comes once someone stops typing', async () => {
    const page = new EventTarget();
    let runs = 0;

    whenQuiet(() => (runs += 1), page, 300);
    page.dispatchEvent(new Event('input'));
    await Bun.sleep(50);
    page.dispatchEvent(new Event('input'));
    await Bun.sleep(50);
    expect(runs).toBe(0);

    await Bun.sleep(500);
    expect(runs).toBe(1);
});

test('what was called off never runs', async () => {
    const page = new EventTarget();
    let runs = 0;

    whenQuiet(() => (runs += 1), page, 10)();
    page.dispatchEvent(new Event('input'));
    await Bun.sleep(30);

    expect(runs).toBe(0);
});
