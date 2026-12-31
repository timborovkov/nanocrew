import type { ReactNode } from 'react';

import AppNotice from '@/components/AppNotice';
import Toasts from '@/components/Toasts';
import { useAppScreen } from '@/lib/app-screen';
import { useBadge } from '@/lib/badge';
import { useNoStrayDrops } from '@/lib/drops';
import { useFeed } from '@/lib/feed';
import { useKeyboard } from '@/lib/keyboard';
import { useLightPrint } from '@/lib/print';
import { useBar, useTheme } from '@/lib/theme';
import { useDetectedTimezone } from '@/lib/timezone';

/** A page a nano made gets the whole screen, without the sidebar. */
export default function PageLayout({ children }: { children: ReactNode }) {
    useFeed();
    useTheme();
    useBar();
    useNoStrayDrops();
    useDetectedTimezone();
    useLightPrint();
    useAppScreen();
    useBadge();
    useKeyboard();

    return (
        <div className="app-screen print:block print:h-auto print:overflow-visible">
            <AppNotice />
            <main className="app-body pr-(--safe-right) pb-(--safe-bottom) pl-(--safe-left) print:block print:overflow-visible">
                {children}
            </main>
            <div className="print:hidden">
                <Toasts />
            </div>
        </div>
    );
}
