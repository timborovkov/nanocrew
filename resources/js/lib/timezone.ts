import { router, usePage } from '@inertiajs/react';
import { useEffect } from 'react';

import { inBackground } from '@/lib/saves';
import type { SharedProps } from '@/lib/types';

/** Tell the server where this browser is, unless it knows already or someone chose. */
export function useDetectedTimezone(): void {
    const { timezone, userName } = usePage<SharedProps>().props;
    const unknown = userName !== null && timezone === null;

    useEffect(() => {
        if (unknown) {
            router.put(
                '/settings/timezone',
                { timezone: Intl.DateTimeFormat().resolvedOptions().timeZone, detected: true },
                inBackground,
            );
        }
    }, [unknown]);
}

/** Every timezone this browser knows, and the one in use, which may go by another name here. */
export function timezones(current: string): string[] {
    return [...new Set([current, 'UTC', ...Intl.supportedValuesOf('timeZone')])].toSorted();
}
