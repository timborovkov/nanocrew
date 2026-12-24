import '../css/app.css';
import { createInertiaApp, router } from '@inertiajs/react';

import AppLayout from '@/layouts/AppLayout';
import PageLayout from '@/layouts/PageLayout';
import SettingsLayout from '@/layouts/SettingsLayout';
import { guardGoingBack } from '@/lib/goingBack';
import { guardTyping } from '@/lib/use-stay';
import { readRefusals } from '@/lib/refusals';

readRefusals();

if (guardGoingBack()) {
    guardTyping();
    void createInertiaApp({
        serverHead: true,
        progress: { color: 'var(--primary)' },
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
