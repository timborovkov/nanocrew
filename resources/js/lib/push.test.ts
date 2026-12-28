import { expect, test } from 'bun:test';

import { fakeBrowser } from '@/lib/browser.fake';
import { deviceName, keyBytes, permission, watchPermission } from '@/lib/push';

test('browsers are told apart by name and system', () => {
    const names: [string, string][] = [
        [
            'Mozilla/5.0 (X11; Linux x86_64) AppleWebKit/537.36 (KHTML, like Gecko) Chrome/140.0.0.0 Safari/537.36',
            'Chrome on Linux',
        ],
        [
            'Mozilla/5.0 (Windows NT 10.0; Win64; x64) AppleWebKit/537.36 (KHTML, like Gecko) Chrome/140.0.0.0 Safari/537.36 Edg/140.0.0.0',
            'Edge on Windows',
        ],
        [
            'Mozilla/5.0 (Macintosh; Intel Mac OS X 10_15_7) AppleWebKit/605.1.15 (KHTML, like Gecko) Version/18.0 Safari/605.1.15',
            'Safari on Mac',
        ],
        [
            'Mozilla/5.0 (Android 15; Mobile; rv:140.0) Gecko/140.0 Firefox/140.0',
            'Firefox on Android',
        ],
        ['something else', 'Browser on an unknown device'],
    ];

    for (const [userAgent, name] of names) {
        expect(deviceName(userAgent)).toBe(name);
    }
});

test('a key is read from its web-safe text', () => {
    expect([...keyBytes('-_8B')]).toEqual([251, 255, 1]);
});

test('a browser is only asked about notifications again once someone comes back to the page', () => {
    const browser = fakeBrowser();
    let answer = 'default';
    let asked = 0;
    let heard = 0;

    Object.defineProperty(browser.window, 'Notification', { value: {} });
    Object.defineProperty(globalThis, 'Notification', {
        configurable: true,
        value: {
            get permission() {
                asked += 1;

                return answer;
            },
        },
    });
    const stop = watchPermission(() => (heard += 1));

    permission();
    permission();
    expect(asked).toBe(1);

    answer = 'granted';
    browser.window.dispatchEvent(new Event('focus'));
    expect(permission()).toBe('granted');
    expect([asked, heard]).toEqual([2, 1]);

    stop();
    Reflect.deleteProperty(globalThis, 'Notification');
    browser.close();
});
