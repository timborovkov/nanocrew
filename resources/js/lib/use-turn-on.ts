import { router } from '@inertiajs/react';
import { useState } from 'react';

import { subscribe } from '@/lib/push';
import { ifOffline, inBackground } from '@/lib/saves';

export const DEVICES_URL = '/settings/notifications/devices';
const FAILED = 'This browser couldn’t turn them on. Try again, or use another browser.';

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
