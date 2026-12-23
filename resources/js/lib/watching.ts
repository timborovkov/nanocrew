import { useEffect } from 'react';

/**
 * Tell the server that a chat is in front of its owner, so nothing notifies them about it. The
 * connection says so for as long as it's open. The address is the chat's, such as `/nanos/1`.
 */
export function useWatching(address: string): void {
    useEffect(() => watch(`${address}/watch`), [address]);
}

function watch(url: string): () => void {
    let source: EventSource | undefined;

    const update = () => {
        const isLooking = document.visibilityState === 'visible' && document.hasFocus();

        if (!isLooking) {
            source?.close();
            source = undefined;
        } else if (!source || source.readyState === EventSource.CLOSED) {
            source = new EventSource(url);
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
