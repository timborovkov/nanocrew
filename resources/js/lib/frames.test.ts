import { describe, expect, test } from 'bun:test';

import { fakeBrowser } from '@/lib/browser.fake';
import type * as frames from '@/lib/frames';
import { readFrame, SANDBOX } from '@/lib/frames';

const here = 'https://nanocrew.test';
const link = (address: unknown) => readFrame({ link: address }, here);

test('HTML never gets the origin of the app', () => {
    expect(SANDBOX).not.toMatch(/same-origin|top-navigation|popups|downloads/);
});

describe('what a frame says', () => {
    test('is that it is ready, or which link someone pressed', () => {
        expect(readFrame({ ready: true }, here)).toEqual({ kind: 'ready' });
        expect(link('https://a.test/b?c#d')).toEqual({
            kind: 'link',
            address: 'https://a.test/b?c#d',
        });
        expect(link('mailto:a@b.test')).toEqual({ kind: 'link', address: 'mailto:a@b.test' });
    });

    test('is nothing if it could do more than open a page', () => {
        for (const address of [
            'javascript:alert(1)',
            'data:text/html,a',
            'blob:https://a.test/1',
            `${here}/p/other.html`,
            '/settings',
            `https://a.test/${'a'.repeat(2000)}`,
            1,
        ]) {
            expect(link(address)).toBeUndefined();
        }

        for (const said of [null, 'ready', 1, {}, { source: 'a' }]) {
            expect(readFrame(said, here)).toBeUndefined();
        }
    });
});

test('HTML that may have frozen the tab waits, and any other runs', async () => {
    const browser = fakeBrowser();
    // The tab is as it was left, so this is a new page in it...
    const load = async (visit: number) =>
        (await import(`@/lib/frames?visit=${visit}`)) as typeof frames;

    try {
        Object.assign(browser.document, { visibilityState: 'visible' });

        const first = await load(1);
        expect(first.mayHaveFrozen('/pages/1/')).toBe(false);
        first.whileRunning('/pages/1/');

        // It never got to say that it went away...
        const second = await load(2);
        expect(second.mayHaveFrozen('/pages/1/')).toBe(true);
        expect(second.mayHaveFrozen('/pages/2/')).toBe(false);

        const stop = second.whileRunning('/pages/1/');
        expect(second.mayHaveFrozen('/pages/1/')).toBe(false);
        stop();
        expect((await load(3)).mayHaveFrozen('/pages/1/')).toBe(false);

        second.whileRunning('/pages/1/');
        browser.window.dispatchEvent(new Event('pagehide'));
        expect((await load(4)).mayHaveFrozen('/pages/1/')).toBe(false);
    } finally {
        browser.close();
    }
});
