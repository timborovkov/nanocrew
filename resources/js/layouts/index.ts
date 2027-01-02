import type { ComponentType, ReactNode } from 'react';

import AppLayout from '@/layouts/AppLayout';
import PageLayout from '@/layouts/PageLayout';
import SettingsLayout from '@/layouts/SettingsLayout';

export type Layout = ComponentType<{ children: ReactNode }>;

/** What goes round a page for someone signed in. */
export function layoutOf(page: string): Layout | Layout[] {
    if (['Pages/App', 'Pages/Show', 'Welcome'].includes(page)) {
        return PageLayout;
    }

    return page.startsWith('Settings/') ? [AppLayout, SettingsLayout] : AppLayout;
}
