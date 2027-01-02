import '../css/app.css';
import { createInertiaApp, router } from '@inertiajs/react';
import type { ComponentType } from 'react';

import type { Layout } from '@/layouts';
import { watchWork } from '@/lib/busy';
import { shareEntries } from '@/lib/entries';
import { guardGoingBack } from '@/lib/goingBack';
import { watchPointing } from '@/lib/focus-ring';
import { watchInstall } from '@/lib/install';
import { watchConnection } from '@/lib/online';
import { isForGuests, isForOutsiders } from '@/lib/outsiders';
import { readRefusals } from '@/lib/refusals';
import { readOnlyNewParts } from '@/lib/parts';
import { keepSameProps } from '@/lib/same';
import { resumeSharing } from '@/lib/share';
import { tabTitle } from '@/lib/titles';
import { watchTyping } from '@/lib/typing';
import { watchLeaving } from '@/lib/unsaved';
import { watchVersion } from '@/lib/updates';
import { guardTyping } from '@/lib/use-stay';
import { visitOptions } from '@/lib/visiting';
import { startWorker } from '@/lib/worker';

const pages = import.meta.glob<{ default: ComponentType }>('./pages/**/*.tsx');
let layoutOf: ((page: string) => Layout | Layout[]) | undefined;

/** Whether a page has nothing round it. `app.html` asks the same. */
function standsAlone(page: string): boolean {
    return (
        ['Error', 'Invite', 'Pages/Shared'].includes(page) ||
        page.startsWith('Auth/') ||
        page.startsWith('Guests/')
    );
}

readRefusals();
watchPointing();
watchTyping();

const { pathname } = window.location;

// What only follows a link never changes...
if (!isForOutsiders(pathname) || isForGuests(pathname)) {
    watchWork();
    watchVersion();
}

// Whoever has no account isn't offered Nanocrew, and gets no worker...
if (!isForOutsiders(pathname)) {
    watchConnection();
    startWorker();
}

// But a guest's artifact is an app too...
if (!isForOutsiders(pathname) || isForGuests(pathname)) {
    watchInstall();
}

if (guardGoingBack()) {
    readOnlyNewParts();
    keepSameProps();
    watchLeaving();
    guardTyping();
    shareEntries();
    resumeSharing();
    void createInertiaApp({
        serverHead: true,
        title: (title, page) => tabTitle(title, page.url),
        progress: { color: 'var(--foreground)' },
        defaults: { visitOptions },
        resolve: async (name) => {
            const page = pages[`./pages/${name}.tsx`];

            if (!page) {
                throw new Error(`There's no page ${name}`);
            }

            // Whoever isn't signed in never needs the sidebar and what it's made of...
            const [{ default: shown }, layouts] = await Promise.all([
                page(),
                standsAlone(name) ? undefined : import('@/layouts'),
            ]);

            layoutOf ??= layouts?.layoutOf;

            return shown;
        },
        layout: (name) => (standsAlone(name) ? undefined : layoutOf?.(name)),
    });
}

if (import.meta.env.DEV && typeof document !== 'undefined') {
    document.addEventListener('laravel:restarted', (event) => {
        event.preventDefault();
        router.reload();
    });
}
