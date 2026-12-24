import { router } from '@inertiajs/react';

/**
 * Let `public/sw.js` stand by, for a page to show without a connection and for what a phone shares.
 * Browsers only have one over HTTPS or on localhost.
 */
export function startWorker(): void {
    const { serviceWorker } = navigator;

    if (!serviceWorker) {
        return;
    }

    // Someone chose a notification...
    serviceWorker.addEventListener('message', ({ data, ports }: MessageEvent<{ open: string }>) => {
        ports[0]?.postMessage('going');

        if (data.open !== window.location.href) {
            router.visit(data.open);
        }
    });

    // Once the page itself is there, because that's what someone waits for...
    window.addEventListener('load', () => {
        serviceWorker.register('/sw.js').catch(() => undefined);
    });
}
