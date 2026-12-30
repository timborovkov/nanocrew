import { http } from '@inertiajs/react';
import { useEffect } from 'react';

/**
 * Tell the server that a chat is in front of its owner, so nothing notifies them about it. The
 * connection says so for as long as it's open, and the page answers when it hears of news there, which marks the
 * chat as read. The address is the chat's, such as `/nanos/1`.
 */
export function useWatching(address: string): void {
    useEffect(() => watch(address), [address]);
}

/** Longer than that, and it may arrive after the connection was gone for a while. */
const PATIENCE = 5000;

function confirm(address: string): void {
    http.getClient()
        .request({
            method: 'post',
            url: `${address}/read`,
            signal: AbortSignal.timeout(PATIENCE),
        })
        // It stays unread, and the page is asked again once it's connected...
        .catch(() => {});
}

function watch(address: string): () => void {
    let source: EventSource | undefined;

    const update = () => {
        const isLooking = document.visibilityState === 'visible' && document.hasFocus();

        if (!isLooking) {
            source?.close();
            source = undefined;
        } else if (!source || source.readyState === EventSource.CLOSED) {
            source = new EventSource(`${address}/watch`);
            source.addEventListener('news', () => confirm(address));
        }
    };

    const events = ['focus', 'blur', 'pagehide', 'pageshow'];

    events.forEach((event) => window.addEventListener(event, update));
    document.addEventListener('visibilitychange', update);
    update();

    return () => {
        events.forEach((event) => window.removeEventListener(event, update));
        document.removeEventListener('visibilitychange', update);
        source?.close();
    };
}
