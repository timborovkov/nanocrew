import { afterAll, expect, mock, test } from 'bun:test';

import * as inertia from '@inertiajs/react';

import { fakeBrowser } from '@/lib/browser.fake';
import * as entries from '@/lib/entries';
import * as goingBack from '@/lib/goingBack';
import * as refusals from '@/lib/refusals';
import * as share from '@/lib/share';
import * as stay from '@/lib/use-stay';

const real = [
    ['@inertiajs/react', { ...inertia }],
    ['@/lib/goingBack', { ...goingBack }],
    ['@/lib/refusals', { ...refusals }],
    ['@/lib/share', { ...share }],
    ['@/lib/use-stay', { ...stay }],
    ['@/lib/entries', { ...entries }],
] as const;

// A page for people with only a link has nothing else that starts first...
const browser = fakeBrowser({ path: '/p/a' });

afterAll(async () => {
    browser.close();

    for (const [name, all] of real) {
        await mock.module(name, () => all);
    }
});

test('what looks after the Back button is there before Inertia listens to it', async () => {
    const calls: string[] = [];
    const note = (name: string) => () => {
        calls.push(name);

        return true;
    };
    const fakes = [
        { createInertiaApp: note('Inertia') },
        { guardGoingBack: note('whose page it is') },
        { readRefusals: note('refusals') },
        { resumeSharing: note('what they shared') },
        { guardTyping: note('what they typed') },
        { shareEntries: note('entries') },
    ];

    for (const [at, [name, all]] of real.entries()) {
        await mock.module(name, () => ({ ...all, ...fakes[at] }));
    }

    await import('@/app');
    expect(calls).toEqual([
        'refusals',
        'whose page it is',
        'what they typed',
        'entries',
        'what they shared',
        'Inertia',
    ]);
});
