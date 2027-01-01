import '../css/app.css';
import { createInertiaApp, router } from '@inertiajs/react';

import AppLayout from '@/layouts/AppLayout';
import PageLayout from '@/layouts/PageLayout';
import SettingsLayout from '@/layouts/SettingsLayout';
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

readRefusals();
watchPointing();
watchTyping();

const { pathname } = window.location;

// What only follows a link never changes...
if (!isForOutsiders(pathname) || isForGuests(pathname)) {
    watchWork();
    watchVersion();
}

// Whoever has no account isn't offered the app, and gets no worker...
if (!isForOutsiders(pathname)) {
    watchConnection();
    startWorker();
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
        layout: (name) => {
            const alone = ['Error', 'Invite', 'Pages/Shared', 'Guests/Join', 'Guests/Show'];

            if (alone.includes(name) || name.startsWith('Auth/')) {
                return undefined;
            }

            if (name === 'Pages/Show' || name === 'Welcome') {
                return PageLayout;
            }

            return name.startsWith('Settings/') ? [AppLayout, SettingsLayout] : AppLayout;
        },
    });
}

if (import.meta.env.DEV && typeof document !== 'undefined') {
    document.addEventListener('laravel:restarted', (event) => {
        event.preventDefault();
        router.reload();
    });
}
