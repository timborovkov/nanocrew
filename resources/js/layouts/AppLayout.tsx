import { usePage } from '@inertiajs/react';
import type { ReactNode } from 'react';

import Loading from '@/components/Loading';
import Sidebar from '@/components/Sidebar';
import { tint } from '@/lib/colors';
import { useNoStrayDrops } from '@/lib/drops';
import { useFeed } from '@/lib/feed';
import { useTheme } from '@/lib/theme';
import { useDetectedTimezone } from '@/lib/timezone';
import type { SharedProps } from '@/lib/types';
import { cn } from '@/lib/utils';
import { useVisiting } from '@/lib/visiting';

/**
 * The sidebar and the page beside it. On a phone, the home page is the sidebar. With a nano's page open,
 * all of it takes on that nano's colour, as soon as someone goes there.
 */
export default function AppLayout({ children }: { children: ReactNode }) {
    const { url, props } = usePage<SharedProps>();
    const visiting = useVisiting();
    const here = url.split('?')[0] ?? '';
    const path = visiting?.path ?? here;
    const isHome = (visiting?.slow ? path : here) === '/';
    const nano = [...props.crew, ...props.archived].find(({ id }) => path === `/nanos/${id}`);
    // The settings keep their own tabs...
    const isWithinSettings = path.startsWith('/settings/') && here.startsWith('/settings/');

    useFeed();
    useTheme();
    useNoStrayDrops();
    useDetectedTimezone();

    return (
        <div
            style={nano && tint(nano.color)}
            className={cn(
                'flex h-dvh overflow-hidden bg-background text-foreground',
                nano && 'tinted',
            )}
        >
            <Sidebar
                path={path}
                className={cn('w-full shrink-0 md:flex md:w-72', !isHome && 'hidden')}
            />
            <main className={cn('relative min-w-0 flex-1', isHome && 'hidden md:block')}>
                {children}
                {visiting?.slow && !isWithinSettings && path !== '/' && (
                    <div className="absolute inset-0 z-30">
                        <Loading path={path} nano={nano} />
                    </div>
                )}
            </main>
        </div>
    );
}
