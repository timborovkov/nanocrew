import { expect, test } from 'bun:test';

import { fewerLeft, keepPlace, leftOf } from '@/lib/gradually';
import { GROWS_ABOVE } from '@/lib/jump';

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

test('what someone reads stays in its place when more comes above it', () => {
    const box = Object.assign(new EventTarget(), {
        scrollTop: 400,
        scrollHeight: 1000,
        style: { overflowAnchor: '' },
    });
    const heard: number[] = [];

    box.addEventListener(GROWS_ABOVE, () => heard.push(box.scrollTop));
    keepPlace(box as unknown as HTMLElement, () => {
        expect(box.style.overflowAnchor).toBe('none');
        box.scrollHeight += 300;
    });

    expect(box.scrollTop).toBe(700);
    expect(box.style.overflowAnchor).toBe('');
    // The timeline has to know how it was before, and how it is now...
    expect(heard).toEqual([400, 700]);
});
