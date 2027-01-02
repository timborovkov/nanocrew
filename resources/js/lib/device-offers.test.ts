import { expect, test } from 'bun:test';

import { offersInstall, offersPush } from '@/lib/device-offers';
import type { Way } from '@/lib/install';

const INSTALL = {
    way: 'button' as Way,
    isSecure: true,
    wasAnswered: true,
    path: '/nanos/1',
    isSettled: false,
};
const PUSH = {
    isInstalled: true,
    support: 'ready',
    permission: 'default',
    path: '/',
    isSettled: false,
} as const;

test('the app is offered once a nano answered, where it can be installed', () => {
    expect(offersInstall(INSTALL)).toBe(true);
    expect(offersInstall({ ...INSTALL, way: 'iphone' })).toBe(true);

    for (const change of [
        { wasAnswered: false },
        { path: '/welcome' },
        { path: '/welcome/model' },
        { path: '/settings/general' },
        // An artifact that's an app of its own...
        { path: '/pages/5/app' },
        { isSettled: true },
        { isSecure: false },
    ]) {
        expect(offersInstall({ ...INSTALL, ...change })).toBe(false);
    }
});

test('nobody is offered what their browser can’t do or has already', () => {
    const ways: Way[] = ['installed', 'added', 'none', 'insecure', 'iphone-in-app', 'chrome'];

    for (const way of ways) {
        expect(offersInstall({ ...INSTALL, way })).toBe(false);
    }
});

test('notifications are offered in the installed app, until they chose', () => {
    expect(offersPush(PUSH)).toBe(true);

    for (const change of [
        { isInstalled: false },
        { support: 'insecure' as const },
        { support: 'denied' as const, permission: undefined },
        { permission: 'granted' as const },
        { path: '/welcome' },
        { path: '/welcome/model' },
        { path: '/settings/general' },
        { isSettled: true },
    ]) {
        expect(offersPush({ ...PUSH, ...change })).toBe(false);
    }
});
