import { usePage } from '@inertiajs/react';
import { useLayoutEffect } from 'react';
import type { ReactNode } from 'react';

import AppNotice from '@/components/AppNotice';
import Loading from '@/components/Loading';
import Sidebar from '@/components/Sidebar';
import Toasts from '@/components/Toasts';
import { useAppScreen } from '@/lib/app-screen';
import { useBadge } from '@/lib/badge';
import { tint } from '@/lib/colors';
import { useNoStrayDrops } from '@/lib/drops';
import { useFeed } from '@/lib/feed';
import { useKeyboard } from '@/lib/keyboard';
import { isSettings } from '@/lib/settings';
import { useBar, useTheme } from '@/lib/theme';
import { useDetectedTimezone } from '@/lib/timezone';
import type { SharedProps } from '@/lib/types';
import { cn } from '@/lib/utils';
import { useVisiting } from '@/lib/visiting';

/**
 * The sidebar and the page beside it. On a phone, the home page is the sidebar. With a nano's page open,
 * what someone says there is in that nano's colour, as soon as they go there.
 */
export default function AppLayout({ children }: { children: ReactNode }) {
    const { url, props } = usePage<SharedProps>();
    const visiting = useVisiting();
    const here = url.split('?')[0] ?? '';
    const path = visiting?.path ?? here;
    const isHome = (visiting?.slow ? path : here) === '/';
    const nano = [...props.crew, ...props.archived].find(({ id }) => path === `/nanos/${id}`);
    const group = props.groups.find(({ id }) => path === `/groups/${id}`);
    // The settings keep their own tabs...
    const isWithinSettings = isSettings(path) && isSettings(here);

    const isCovered = !!visiting?.slow && !isWithinSettings && path !== '/';

    useFeed();
    useTheme();
    useBar(nano?.color);
    useNoStrayDrops();
    useDetectedTimezone();
    useAppScreen();
    useBadge();
    useKeyboard();
    useKeptFocus(isCovered);

    return (
        <div
            style={nano && tint(nano.color)}
            className={cn('app-screen md:bg-sidebar', nano && 'tinted')}
        >
            <AppNotice />
            <div className="app-body">
                <Sidebar
                    path={path}
                    className={cn(
                        'w-full shrink-0 pb-(--safe-bottom) pl-(--safe-left) max-md:pr-(--safe-right) md:flex md:w-[calc(18rem+var(--safe-left))]',
                        !isHome && 'hidden',
                    )}
                />
                <main
                    className={cn(
                        'app-page relative min-w-0 flex-1 bg-background pr-(--safe-right) pb-(--safe-bottom) max-md:pl-(--safe-left)',
                        // A sheet of its own, on the ground the sidebar is on...
                        'md:my-2 md:mr-2 md:overflow-hidden md:rounded-2xl md:border',
                        isHome && 'hidden md:block',
                    )}
                >
                    {/* Or Enter could still send a message to the nano they're leaving... */}
                    <div inert={isCovered} className="contents">
                        {children}
                    </div>
                    {isCovered && (
                        <div className="absolute inset-0 z-30">
                            <Loading path={path} nano={nano} group={group} />
                        </div>
                    )}
                </main>
            </div>
            <Toasts />
        </div>
    );
}

/** Someone who stays after all, because the next page didn't open, goes on where they were. */
function useKeptFocus(isCovered: boolean): void {
    useLayoutEffect(() => {
        if (!isCovered) {
            return undefined;
        }

        const had = document.activeElement;

        return () => {
            if (had instanceof HTMLElement && document.activeElement === document.body) {
                had.focus();
            }
        };
    }, [isCovered]);
}
