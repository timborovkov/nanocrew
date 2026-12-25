import { usePage } from '@inertiajs/react';
import type { ReactNode } from 'react';

import WaitingDictation from '@/components/chat/WaitingDictation';
import Sidebar from '@/components/Sidebar';
import { useNoStrayDrops } from '@/lib/drops';
import { useFeed } from '@/lib/feed';
import { useTheme } from '@/lib/theme';
import { useDetectedTimezone } from '@/lib/timezone';
import { cn } from '@/lib/utils';

/** The sidebar and the page beside it. On a phone, the home page is the sidebar. */
export default function AppLayout({ children }: { children: ReactNode }) {
    const isHome = usePage().url.split('?')[0] === '/';

    useFeed();
    useTheme();
    useNoStrayDrops();
    useDetectedTimezone();

    return (
        <div className="flex h-dvh flex-col overflow-hidden">
            <WaitingDictation />
            <div className="flex min-h-0 flex-1">
                <Sidebar className={cn('w-full shrink-0 md:flex md:w-72', !isHome && 'hidden')} />
                <main className={cn('min-w-0 flex-1', isHome && 'hidden md:block')}>
                    {children}
                </main>
            </div>
        </div>
    );
}
