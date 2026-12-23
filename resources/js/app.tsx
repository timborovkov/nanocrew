import '../css/app.css';
import { createInertiaApp, router } from '@inertiajs/react';

import AppLayout from '@/layouts/AppLayout';
import SettingsLayout from '@/layouts/SettingsLayout';
import { readRefusals } from '@/lib/refusals';

readRefusals();

void createInertiaApp({
    serverHead: true,
    progress: { color: 'var(--primary)' },
    layout: (name) => {
        if (name === 'Error' || name === 'Invite' || name.startsWith('Auth/')) {
            return undefined;
        }

        return name.startsWith('Settings/') ? [AppLayout, SettingsLayout] : AppLayout;
    },
});

if (import.meta.env.DEV && typeof document !== 'undefined') {
    document.addEventListener('laravel:restarted', (event) => {
        event.preventDefault();
        router.reload();
    });
}
