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

/** The script of the real frame, in a page where time only passes when a test says so. */
async function openFrame() {
    const file = new URL('../../../src/http/handlers/page_frames.rs', import.meta.url);
    const [, script = ''] = /<script>([^]*?)<\/script>/.exec(await Bun.file(file).text()) ?? [];
    const app = { postMessage: () => undefined };
    const heard: ((event: object) => void)[] = [];
    const later: { at: number; run: (time: number) => void }[] = [];
    let now = 0;
    let isInside = false;
    let slowness = 0;
    const moving = {
        playState: 'running',
        pause: () => void (moving.playState = 'paused'),
        play: () => void (moving.playState = 'running'),
    };
    const window: Record<string, unknown> = {
        parent: app,
        requestAnimationFrame: (run: (time: number) => void) => later.push({ at: now + 16, run }),
    };
    const page = {
        window,
        document: {
            open: () => undefined,
            write: () => undefined,
            close: () => undefined,
            hasFocus: () => isInside,
            getAnimations: () => [moving],
        },
        addEventListener: (type: string, run: (event: object) => void) =>
            type === 'message' && heard.push(run),
        performance: { now: () => now },
        setTimeout: (run: () => void, wait: number) => later.push({ at: now + wait, run }),
        requestAnimationFrame: window.requestAnimationFrame,
    };
    const pass = (until: number) => {
        while (now < until) {
            const [next] = later.sort((one, other) => one.at - other.at);

            if (!next || next.at > until) {
                break;
            }

            later.shift();
            now = Math.max(now, next.at) + slowness;
            next.run(now);
        }

        now = Math.max(now, until);
    };
    const tell = (data: object) => heard.forEach((run) => run({ source: app, data }));

    // eslint-disable-next-line no-implied-eval
    const start = new Function(...Object.keys(page), script) as (...parts: unknown[]) => void;
    start(...Object.values(page));
    tell({ source: '<p>Costs</p>' });

    return {
        type: () => tell({ typing: true }),
        press: () => {
            isInside = true;
        },
        /** Whether what CSS moves still does after that time, if drawing a frame takes this much longer. */
        moves: (cost: number, during: number) => {
            slowness = cost;
            pass(now + during);
            slowness = 0;

            return moving.playState === 'running';
        },
        /** How often an animation draws in that time, if each takes this long. */
        draws: (cost: number, during: number) => {
            const ask = window.requestAnimationFrame as (run: () => void) => number;
            const until = now + during;
            let count = 0;
            let id: number;
            const draw = () => {
                count += 1;
                now += cost;
                id = ask(draw);
            };

            id = ask(draw);

            pass(until);
            (window.cancelAnimationFrame as (id: number) => void)(id);

            return count;
        },
    };
}

describe('an animation in a frame', () => {
    test('runs as ever if it takes no time, also while someone types', async () => {
        const frame = await openFrame();
        expect(frame.draws(1, 1000)).toBeGreaterThan(55);
        frame.type();
        expect(frame.draws(1, 1000)).toBeGreaterThan(55);
    });

    test('leaves time for the page around it if it takes long, unless they are busy in it', async () => {
        const watched = await openFrame();
        const used = await openFrame();
        used.press();

        expect(watched.draws(80, 4000)).toBeLessThan(23);
        expect(used.draws(80, 4000)).toBeGreaterThan(35);
    });

    test('holds still while someone types, if it takes long', async () => {
        const frame = await openFrame();
        frame.draws(80, 1000);
        frame.type();
        expect(frame.draws(80, 300)).toBe(0);
        expect(frame.draws(80, 1000)).toBeGreaterThan(3);
    });
    test('stops for someone who types if CSS moves it and that takes long', async () => {
        const light = await openFrame();
        light.type();
        expect(light.moves(0, 200)).toBe(true);

        const heavy = await openFrame();
        heavy.type();
        expect(heavy.moves(80, 300)).toBe(false);
        heavy.type();
        expect(heavy.moves(80, 300)).toBe(false);
        expect(heavy.moves(80, 1000)).toBe(true);
    });
});
