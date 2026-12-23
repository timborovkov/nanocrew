import type { ReactNode } from 'react';

import { useNoStrayDrops } from '@/lib/drops';
import { useFeed } from '@/lib/feed';
import { useLightPrint } from '@/lib/print';
import { useTheme } from '@/lib/theme';
import { useDetectedTimezone } from '@/lib/timezone';

/** A page a nano made gets the whole screen, without the sidebar. */
export default function PageLayout({ children }: { children: ReactNode }) {
    useFeed();
    useTheme();
    useNoStrayDrops();
    useDetectedTimezone();
    useLightPrint();

    return (
        <main className="flex h-dvh overflow-hidden print:block print:h-auto print:overflow-visible">
            {children}
        </main>
    );
}
