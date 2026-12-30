import { createLine, LEAVE } from '@/lib/feed-line';
import type { Heard } from '@/lib/feed-line';

/** Holds the one connection to the feed for all tabs. `lib/feed-line.ts` starts it. */
const line = createLine(() => new EventSource('/feed'));

self.addEventListener('connect', (event) => {
    const [port] = (event as MessageEvent).ports;

    if (!port) {
        return;
    }

    if (typeof EventSource === 'undefined') {
        port.postMessage({ kind: 'unable' } satisfies Heard);

        return;
    }

    port.onmessage = ({ data }) => {
        if (data === LEAVE) {
            line.leave(port);
            port.close();
        }
    };
    line.join(port);
});
