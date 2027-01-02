import { usePage } from '@inertiajs/react';
import { useLayoutEffect } from 'react';
import type { ReactNode } from 'react';

import AppNotice from '@/components/AppNotice';
import Loading from '@/components/Loading';
import Sidebar from '@/components/Sidebar';
import SkipLink from '@/components/SkipLink';
import TabBar from '@/components/TabBar';
import Toasts from '@/components/Toasts';
import { useAppScreen } from '@/lib/app-screen';
import { useBadge } from '@/lib/badge';
import { tint } from '@/lib/colors';
import { useNoStrayDrops } from '@/lib/drops';
import { useFeed } from '@/lib/feed';
import { useKeyboard } from '@/lib/keyboard';
import { useSearchKey } from '@/lib/chat-search';
import { isSettings } from '@/lib/settings';
import { useBar, useTheme } from '@/lib/theme';
import { useDetectedTimezone } from '@/lib/timezone';
import { isSideChat, nanoAt } from '@/lib/side-chats';
import type { Nano, SharedProps } from '@/lib/types';
import { useStack, WayBack } from '@/lib/use-stack';
import { cn } from '@/lib/utils';
import { useVisiting } from '@/lib/visiting';
import { useWarmPlaces } from '@/lib/warm';

/**
 * The sidebar and the page beside it. On a phone, the home page is the sidebar, and a chat lies on top. A nano's page is in its
 * colour, and nothing around it: everything that inherits one is styled again with it, and a press has to wait for that.
 */
export default function AppLayout({ children }: { children: ReactNode }) {
    const { url, props } = usePage<SharedProps & { nano?: Nano }>();
    const visiting = useVisiting();
    const here = url.split('?')[0] ?? '';
    const path = visiting?.path ?? here;
    const stack = useStack(here, visiting);
    const nano = nanoAt(path, props);
    // A chat that was just opened, or is an archived nano's, isn't in the list...
    const shown = nanoAt(here, props) ?? (isSideChat(here) ? props.nano : undefined);
    const group = props.groups.find(({ id }) => path === `/groups/${id}`);
    // The settings keep their own tabs...
    const isWithinSettings = isSettings(path) && isSettings(here);

    // On a phone it slides in, so there's time to see what's coming...
    const isCovered =
        !!visiting && (visiting.slow || stack.goesIn) && !isWithinSettings && path !== '/';

    useFeed();
    useTheme();
    useBar();
    useWarmPlaces();
    useNoStrayDrops();
    useDetectedTimezone();
    useAppScreen();
    useBadge();
    useKeyboard();
    useSearchKey();
    useKeptFocus(isCovered);

    return (
        <div className="app-screen md:bg-sidebar">
            <SkipLink />
            <AppNotice />
            <div {...stack.stage} className="app-body">
                <Sidebar
                    path={path}
                    className="app-under flex w-full shrink-0 pb-(--safe-bottom) pl-(--safe-left) max-md:pr-(--safe-right) md:w-[calc(18rem+var(--safe-left))]"
                />
                <TabBar path={path} />
                <main
                    onPointerDown={stack.pull}
                    className={cn(
                        'app-page relative min-w-0 outline-none flex-1 bg-background pr-(--safe-right) pb-(--safe-bottom) max-md:pl-(--safe-left)',
                        // A sheet of its own, on the ground the sidebar is on...
                        'md:my-2 md:mr-2 md:overflow-hidden md:rounded-2xl md:border',
                    )}
                >
                    {/* Or Enter could still send a message to the nano they're leaving... */}
                    <WayBack value={stack.leave}>
                        <div
                            inert={isCovered}
                            style={shown && tint(shown.color)}
                            className={cn('contents', shown && 'tinted')}
                        >
                            {children}
                        </div>
                        {isCovered && (
                            <div className="absolute inset-0 z-30">
                                <Loading path={path} nano={nano} group={group} />
                            </div>
                        )}
                    </WayBack>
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
