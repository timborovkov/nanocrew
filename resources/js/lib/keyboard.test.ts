import { describe, expect, test } from 'bun:test';

import { covered, shrunk, watchKeyboard } from '@/lib/keyboard';

test('a keyboard covers what is missing from view', () => {
    expect(covered(844, { height: 508.4, scale: 1 })).toBe(336);
});

test('nothing covers a page that is all in view, or that has a small bar over it', () => {
    expect(covered(844, { height: 844, scale: 1 })).toBe(0);
    expect(covered(844, { height: 794, scale: 1 })).toBe(0);
    expect(covered(700, { height: 760, scale: 1 })).toBe(0);
});

test('zooming in is not a keyboard', () => {
    expect(covered(844, { height: 422, scale: 2 })).toBe(0);
});

test('a page that stays small after the keyboard is gone is shrunk', () => {
    expect(shrunk(844, 508, 1)).toBe(true);
    expect(shrunk(844, 844, 1)).toBe(false);
    expect(shrunk(844, 794, 1)).toBe(false);
    expect(shrunk(844, 422, 2)).toBe(false);
});

/** As much of a page as the keyboard watcher looks at, and what it did to it. */
function page(full = 844) {
    const values = new Map<string, string>();
    const scrolled: (number | string)[][] = [];
    const field = { scrollIntoView: () => void scrolled.push(['into view']) };
    const seen = Object.assign(new EventTarget(), { height: full, scale: 1, offsetTop: 0 });
    const root = {
        height: full,
        get clientHeight() {
            return this.height;
        },
        style: {
            setProperty: (name: string, value: string) => void values.set(name, value),
            removeProperty: (name: string) => void values.delete(name),
        },
    };
    const part = { scrollTop: 120 };
    // The home list and other parts that scroll without being marked as one...
    const list = { scrollTop: 300 };
    const atTop = { scrollTop: 0 };
    let shown = true;
    const screen = {
        style: { display: '' },
        get offsetHeight() {
            // Reading it makes the browser measure the page again...
            if (screen.style.display === 'none') {
                shown = false;
                root.height = full;
                seen.height = full;

                // ...and hiding it loses where each part was scrolled to.
                for (const scrolled of [part, list, atTop]) {
                    scrolled.scrollTop = 0;
                }
            }

            return 0;
        },
    };
    const view = Object.assign(new EventTarget(), {
        innerWidth: 390,
        scrollY: 0,
        scrollTo: (x: number, y: number) => void scrolled.push([x, y]),
    });
    const doc = Object.assign(new EventTarget(), {
        activeElement: { tagName: 'BODY', scrollIntoView: field.scrollIntoView },
        querySelector: (selector: string) => (selector === '.app-screen' ? screen : null),
        querySelectorAll: (selector: string) =>
            selector === '[data-scroller]' ? [part] : [part, list, atTop],
    });

    const stop = watchKeyboard(
        seen,
        root as unknown as Parameters<typeof watchKeyboard>[1],
        view as unknown as Parameters<typeof watchKeyboard>[2],
        doc as unknown as Parameters<typeof watchKeyboard>[3],
    );

    return {
        values,
        scrolled,
        seen,
        root,
        part,
        list,
        view,
        doc,
        stop,
        get healed() {
            return !shown;
        },
        /** A keyboard opened over the page, as an iPhone lays it. */
        open: (height: number) => {
            seen.height = height;
            seen.dispatchEvent(new Event('resize'));
        },
        /** A keyboard left the page. */
        close: () => {
            seen.height = full;
            seen.dispatchEvent(new Event('resize'));
        },
        /** The keyboard left, but the page stayed as small as it was under it. */
        stuck: (height: number) => {
            root.height = height;
            seen.height = height;
        },
        /** A field on the page let go of the keyboard. */
        letGo: () => doc.dispatchEvent(new Event('focusout')),
    };
}

describe('a keyboard on the page', () => {
    test('lifts the page over the keyboard, keeps the bottom bar clear, and puts things back', () => {
        const p = page();

        expect(p.values.get('--keyboard')).toBe('0px');

        p.open(508);

        expect(p.values.get('--keyboard')).toBe('336px');
        expect(p.values.get('--safe-bottom')).toBe('0px');

        p.close();

        expect(p.values.get('--keyboard')).toBe('0px');
        expect(p.values.get('--safe-bottom')).toBeUndefined();
    });

    test('brings the field in sight when the keyboard opens, not every time the page moves', () => {
        const p = page();
        // Someone typed in the last field they touched...
        p.doc.activeElement = {
            tagName: 'TEXTAREA',
            scrollIntoView: () => void p.scrolled.push(['into view']),
        };

        p.open(508);
        // The browser slides the page to show the field, which is a scroll, not a resize...
        p.seen.offsetTop = 40;
        p.seen.dispatchEvent(new Event('scroll'));
        p.seen.offsetTop = 60;
        p.seen.dispatchEvent(new Event('scroll'));

        expect(p.scrolled.filter(([where]) => where === 'into view')).toHaveLength(1);
    });

    test('follows the page when a browser slides it up for a field, without a resize', () => {
        const p = page();

        p.scrolled.length = 0;
        p.seen.offsetTop = 40;
        p.seen.dispatchEvent(new Event('scroll'));

        expect(p.scrolled).toEqual([[0, 0]]);
    });

    test('takes back every slide that comes after the keyboard opened', () => {
        const p = page();

        p.open(508);
        p.scrolled.length = 0;

        for (const offset of [120, 336]) {
            p.seen.offsetTop = offset;
            p.seen.dispatchEvent(new Event('scroll'));
        }

        expect(p.scrolled).toEqual([
            [0, 0],
            [0, 0],
        ]);
    });

    test('takes back a slide of the whole page, which the visual viewport says nothing about', () => {
        const p = page();

        p.open(508);
        p.scrolled.length = 0;
        p.view.scrollY = 336;
        p.view.dispatchEvent(new Event('scroll'));

        expect(p.scrolled).toEqual([[0, 0]]);
    });

    test('looks again once the page rests, and leaves it alone when it is in place', async () => {
        const p = page();

        p.open(508);
        p.seen.offsetTop = 336;
        p.seen.dispatchEvent(new Event('scroll'));
        p.scrolled.length = 0;
        // The first try was ignored, because a finger was still on the page...
        await Bun.sleep(200);

        expect(p.scrolled).toEqual([[0, 0]]);

        p.seen.offsetTop = 0;
        p.seen.dispatchEvent(new Event('scroll'));
        await Bun.sleep(200);

        expect(p.scrolled).toHaveLength(1);
    });

    test('lets someone who zoomed in move around, and stops when the page is left', async () => {
        const p = page();

        p.scrolled.length = 0;
        p.seen.scale = 2;
        p.seen.height = 422;
        p.seen.offsetTop = 200;
        p.seen.dispatchEvent(new Event('scroll'));
        await Bun.sleep(200);

        expect(p.scrolled).toEqual([]);

        p.seen.scale = 1;
        p.seen.height = 844;
        p.seen.dispatchEvent(new Event('scroll'));
        p.stop();
        p.scrolled.length = 0;
        p.seen.dispatchEvent(new Event('scroll'));
        p.view.dispatchEvent(new Event('scroll'));
        await Bun.sleep(200);

        expect(p.scrolled).toEqual([]);
    });

    test('asks the browser to measure the page again when it stayed small', async () => {
        const p = page();

        // The keyboard was over the page...
        p.open(508);
        // ...and the page stayed as small as that after it went...
        p.stuck(508);
        p.seen.dispatchEvent(new Event('resize'));

        p.letGo();
        await Bun.sleep(400);

        expect(p.healed).toBe(true);
        expect(p.root.height).toBe(844);
        // The page is whole again, with nothing lifted for a keyboard that is gone...
        expect(p.values.get('--keyboard')).toBe('0px');
        expect(p.values.get('--safe-bottom')).toBeUndefined();
        // Whatever scrolls on the page stays where it was, marked as a scroller or not...
        expect(p.part.scrollTop).toBe(120);
        expect(p.list.scrollTop).toBe(300);
    });

    test('keeps the home list where it was, though it is not marked as a scroller', async () => {
        const p = page();

        p.open(508);
        p.stuck(508);
        p.seen.dispatchEvent(new Event('resize'));

        p.letGo();
        await Bun.sleep(400);

        expect(p.healed).toBe(true);
        expect(p.list.scrollTop).toBe(300);
        expect(p.part.scrollTop).toBe(120);
    });

    test('asks the browser to measure the page again when the keyboard goes without a word', async () => {
        const p = page();

        p.open(508);
        // The page stayed as small as it was under the keyboard, and no field said it let go...
        p.stuck(508);
        p.seen.dispatchEvent(new Event('resize'));
        await Bun.sleep(400);

        expect(p.healed).toBe(true);
    });

    test('leaves a page alone that was never under a keyboard, as after turning it sideways', async () => {
        const p = page();

        // It was turned, and is smaller for a reason of its own...
        p.stuck(390);
        p.letGo();
        await Bun.sleep(400);

        expect(p.healed).toBe(false);
    });

    test('leaves the page alone while something on it still has the keyboard', async () => {
        const p = page();

        p.stuck(508);
        // Focus moved to the next field, so someone is still typing...
        p.doc.activeElement = { tagName: 'INPUT', scrollIntoView: () => undefined };
        p.letGo();
        await Bun.sleep(400);

        expect(p.healed).toBe(false);
    });
});
