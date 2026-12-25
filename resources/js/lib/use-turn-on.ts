import { router } from '@inertiajs/react';
import { useState, useSyncExternalStore } from 'react';

import { pushSupport, subscribe } from '@/lib/push';
import type { Support } from '@/lib/push';
import { ifOffline, inBackground } from '@/lib/saves';

export const DEVICES_URL = '/settings/notifications/devices';
const FAILED = 'This browser couldn’t turn them on. Try again, or use another browser.';

/** Nothing says when a permission changed, but it's read again whenever its component is drawn. */
const never = () => () => undefined;

/** Read like this, because the compiler keeps what a component only calls. */
export function usePushSupport(): Support {
    return useSyncExternalStore(never, pushSupport);
}

/** What someone answered this browser about notifications, if it has any. */
export function usePermission(): NotificationPermission | undefined {
    return useSyncExternalStore(never, () =>
        'Notification' in window ? Notification.permission : undefined,
    );
}

/** Turn on notifications in this browser. Only a click may do that, and with the key already there. */
export function useTurnOn() {
    const [error, setError] = useState<string>();
    const [isBusy, setIsBusy] = useState(false);

    function turnOn(key: string) {
        setError(undefined);
        setIsBusy(true);

        subscribe(key)
            .then((browser) => {
                if (!browser) {
                    setIsBusy(false);
                    setError('You didn’t allow notifications, so they stay off.');

                    return;
                }

                router.post(DEVICES_URL, browser, {
                    ...inBackground,
                    ...ifOffline(setError),
                    onError: (errors) => setError(errors.endpoint ?? FAILED),
                    onFinish: () => setIsBusy(false),
                });
            })
            .catch(() => {
                setIsBusy(false);
                setError(FAILED);
            });
    }

    return { turnOn, isBusy, error, setError };
}
