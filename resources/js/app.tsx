import '../css/app.css';
import { createInertiaApp, router } from '@inertiajs/react';

import AppLayout from '@/layouts/AppLayout';
import PageLayout from '@/layouts/PageLayout';
import SettingsLayout from '@/layouts/SettingsLayout';
import { watchWork } from '@/lib/busy';
import { guardGoingBack } from '@/lib/goingBack';
import { watchInstall } from '@/lib/install';
import { watchConnection } from '@/lib/online';
import { readRefusals } from '@/lib/refusals';
import { resumeSharing } from '@/lib/share';
import { tabTitle } from '@/lib/titles';
import { watchVersion } from '@/lib/updates';
import { guardTyping } from '@/lib/use-stay';
import { showsWhatComes } from '@/lib/visiting';
import { isForMembers, startWorker } from '@/lib/worker';

readRefusals();

if (isForMembers(window.location.pathname)) {
    watchWork();
    watchConnection();
    startWorker();
    watchInstall();
    watchVersion();
}

if (guardGoingBack()) {
    guardTyping();
    resumeSharing();
    void createInertiaApp({
        serverHead: true,
        title: (title, page) => tabTitle(title, page.url),
        progress: { color: 'var(--foreground)' },
        defaults: {
            visitOptions: (href, { method = 'get' }) => ({
                // Where the page itself shows what's coming, a bar on top would say it twice...
                showProgress: method !== 'get' || !showsWhatComes(href),
            }),
        },
        layout: (name) => {
            const alone = ['Error', 'Invite', 'Pages/Shared'];

            if (alone.includes(name) || name.startsWith('Auth/')) {
                return undefined;
            }

            if (name === 'Pages/Show') {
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
