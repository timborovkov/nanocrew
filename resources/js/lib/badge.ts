import { usePage } from '@inertiajs/react';
import { useEffect } from 'react';

import { isArtifactWindow } from '@/lib/own-app';
import type { SharedProps } from '@/lib/types';

/** Not every browser has these, and an iPhone only once someone allowed notifications. */
interface Icon {
    setAppBadge?: (count: number) => Promise<void>;
    clearAppBadge?: () => Promise<void>;
}

/** Put a number on the installed app's icon, or take it away. */
export function showBadge(count: number): void {
    const icon = navigator as Icon;
    const done = count > 0 ? icon.setAppBadge?.(count) : icon.clearAppBadge?.();

    done?.catch(() => undefined);
}

/**
 * Keep the number of approvals that wait on the app's icon. While no page is open, `public/sw.js` does
 * that with each notification. Nobody is signed in on the pages to log in, so there it goes away.
 */
export function useBadge(): void {
    const { component, props } = usePage<Partial<SharedProps>>();
    const { toApprove = 0 } = props;
    // An artifact that's an app has an icon of its own, and nothing waits there...
    const isOurs = component !== 'Pages/App' && !isArtifactWindow();

    useEffect(() => {
        if (isOurs) {
            showBadge(toApprove);
        }
    }, [isOurs, toApprove]);
}
