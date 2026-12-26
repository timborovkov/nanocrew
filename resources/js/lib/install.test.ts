import { expect, test } from 'bun:test';

import { fakeBrowser } from '@/lib/browser.fake';
import { isInstalled, isOnlyHere, mayHavePasskeys, wayFor } from '@/lib/install';
import type { Way } from '@/lib/install';

const IPHONE =
    'Mozilla/5.0 (iPhone; CPU iPhone OS 18_7 like Mac OS X) AppleWebKit/605.1.15 (KHTML, like Gecko)';
const MAC = 'Mozilla/5.0 (Macintosh; Intel Mac OS X 10_15_7) AppleWebKit';
const SAFARI = `${MAC}/605.1.15 (KHTML, like Gecko)`;
const CHROME = 'AppleWebKit/537.36 (KHTML, like Gecko) Chrome/143.0.0.0';
const WINDOWS = 'Mozilla/5.0 (Windows NT 10.0; Win64; x64';
const ANDROID = 'Mozilla/5.0 (Linux; Android 10; K)';

const PHONES: [string, Way][] = [
    [`${IPHONE} Version/18.6 Mobile/15E148 Safari/604.1`, 'iphone-old'],
    [`${IPHONE} Version/26.0 Mobile/15E148 Safari/604.1`, 'iphone'],
    [`${IPHONE} Version/27.1 Mobile/15E148 Safari/604.1`, 'iphone'],
    // An iPad says it's a Mac...
    [`${SAFARI} Version/17.4 Safari/605.1.15`, 'iphone-old'],
    [`${SAFARI} Version/26.2 Safari/605.1.15`, 'iphone'],
    [`${IPHONE} CriOS/143.0.7499.92 Mobile/15E148 Safari/604.1`, 'iphone-chrome'],
    [`${IPHONE} FxiOS/146.0 Mobile/15E148 Safari/605.1.15`, 'iphone-firefox'],
    [`${IPHONE} Version/18.0 EdgiOS/143.0.0.0 Mobile/15E148 Safari/604.1`, 'iphone-elsewhere'],
    [`${IPHONE} GSA/399.2 Mobile/15E148 Safari/604.1`, 'iphone-in-app'],
    [`${IPHONE} Mobile/22H20 Instagram 408.0.0.31.81 (iPhone15,2; iOS 18_7)`, 'iphone-in-app'],
    [`${IPHONE} Mobile/22H20 [FBAN/FBIOS;FBAV/540.0.0.41.70]`, 'iphone-in-app'],
    [`${IPHONE} Mobile/22H20 [LinkedInApp]/9.31.1`, 'iphone-in-app'],
    [`${IPHONE} Mobile/22H20`, 'iphone-in-app'],
    [`${ANDROID} ${CHROME} Mobile Safari/537.36`, 'android'],
    [`${ANDROID} ${CHROME} Mobile Safari/537.36 EdgA/143.0.0.0`, 'android-edge'],
    [
        `${ANDROID} AppleWebKit/537.36 (KHTML, like Gecko) SamsungBrowser/29.0 Chrome/136.0.0.0 Mobile Safari/537.36`,
        'android-samsung',
    ],
    ['Mozilla/5.0 (Android 15; Mobile; rv:146.0) Gecko/146.0 Firefox/146.0', 'android-firefox'],
    [
        'Mozilla/5.0 (Linux; Android 15; Pixel 9 Build/AP4A; wv) AppleWebKit/537.36 (KHTML, like Gecko) Version/4.0 Chrome/143.0.0.0 Mobile Safari/537.36 Slack/25.12',
        'android-in-app',
    ],
];

const COMPUTERS: [string, Way][] = [
    [`${SAFARI} Version/26.0 Safari/605.1.15`, 'mac'],
    [`${SAFARI} Version/16.6 Safari/605.1.15`, 'none'],
    [`${MAC}/537.36 (KHTML, like Gecko) Chrome/143.0.0.0 Safari/537.36`, 'chrome'],
    [`${WINDOWS}) ${CHROME} Safari/537.36`, 'chrome'],
    [`${WINDOWS}) ${CHROME} Safari/537.36 Edg/143.0.0.0`, 'edge'],
    [`${WINDOWS}; rv:146.0) Gecko/20100101 Firefox/146.0`, 'firefox'],
    [`${WINDOWS}; rv:140.0) Gecko/20100101 Firefox/140.0`, 'none'],
    ['Mozilla/5.0 (X11; Linux x86_64; rv:146.0) Gecko/20100101 Firefox/146.0', 'none'],
];

test('everyone gets the steps for their own browser', () => {
    for (const [agent, way] of PHONES) {
        expect([agent, wayFor(agent, 5, true)]).toEqual([agent, way]);
    }

    for (const [agent, way] of COMPUTERS) {
        expect([agent, wayFor(agent, 0, true)]).toEqual([agent, way]);
    }
});

test('without HTTPS only an iPhone still has steps', () => {
    for (const [agent, way] of PHONES) {
        expect(wayFor(agent, 5, false)).toBe(way.startsWith('iphone') ? way : 'insecure');
    }

    for (const [agent] of COMPUTERS) {
        expect(wayFor(agent, 0, false)).toBe('insecure');
    }
});

test('a phone can’t open an address that only works here', () => {
    for (const host of ['localhost', 'nano.localhost', '127.0.0.1', '127.1.2.3', '[::1]']) {
        expect([host, isOnlyHere(host)]).toEqual([host, true]);
    }

    for (const host of [
        '192.168.1.20',
        'nanos.example.com',
        'localhost.example.com',
        'nas.local',
    ]) {
        expect([host, isOnlyHere(host)]).toEqual([host, false]);
    }
});

test('passkeys need HTTPS and a name', () => {
    expect(mayHavePasskeys('nanos.example.com', true)).toBe(true);
    expect(mayHavePasskeys('nanos.example.com', false)).toBe(false);
    expect(mayHavePasskeys('192.168.1.20', true)).toBe(false);
    expect(mayHavePasskeys('[fd00::1]', true)).toBe(false);
});

/** Chrome leaves out a picture that breaks one of these: https://web.dev/articles/web-apps/richer-install-ui */
test('the pictures in the manifest are as Chrome wants them', async () => {
    const root = `${import.meta.dir}/../../../public`;
    const { screenshots } = (await Bun.file(`${root}/manifest.webmanifest`).json()) as {
        screenshots: { src: string; sizes: string; type: string; form_factor: string }[];
    };

    expect(screenshots.map((one) => one.form_factor)).toEqual(['narrow', 'wide']);

    for (const { src, sizes, type } of screenshots) {
        const { width, height, format } = await new Bun.Image(
            await Bun.file(root + src).bytes(),
        ).metadata();

        expect(`image/${format}`).toBe(type);
        expect(`${width}x${height}`).toBe(sizes);
        expect(Math.min(width, height)).toBeGreaterThanOrEqual(320);
        expect(Math.max(width, height) / Math.min(width, height)).toBeLessThanOrEqual(2.3);
    }
});

test('the app is installed in a window of its own, with or without the bar of the system', () => {
    for (const [media, installed] of [
        [['standalone'], true],
        [['window-controls-overlay'], true],
        [[], false],
    ] as const) {
        const browser = fakeBrowser({ media: [...media] });

        expect(isInstalled()).toBe(installed);
        browser.close();
    }
});
