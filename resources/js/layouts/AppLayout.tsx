import { usePage } from '@inertiajs/react';
import type { ReactNode } from 'react';

import AppNotice from '@/components/AppNotice';
import Sidebar from '@/components/Sidebar';
import { useNoStrayDrops } from '@/lib/drops';
import { useFeed } from '@/lib/feed';
import { useKeyboard } from '@/lib/keyboard';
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
    useKeyboard();

    return (
        <div className="app-screen">
            <AppNotice />
            <div className="app-body">
                <Sidebar
                    className={cn(
                        'w-full shrink-0 pb-(--safe-bottom) pl-(--safe-left) max-md:pr-(--safe-right) md:flex md:w-[calc(18rem+var(--safe-left))]',
                        !isHome && 'hidden',
                    )}
                />
                <main
                    className={cn(
                        'min-w-0 flex-1 pr-(--safe-right) pb-(--safe-bottom) max-md:pl-(--safe-left)',
                        isHome && 'hidden md:block',
                    )}
                >
                    {children}
                </main>
            </div>
        </div>
    );
}
