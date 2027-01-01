import { createDrafts } from '@/lib/whole-drafts';

/** How long to wait after the server refused, before asking again. */
const RETRY_DELAY = 3000;

/** What a page hears from the line. */
export type Heard =
    /** An event of the server, as it came. */
    | { kind: 'event'; data: string }
    /** The connection broke. `refused` says that it won't come back by itself. */
    | { kind: 'broke'; refused: boolean }
    /** Connections can't be made here, so the page has to make its own. */
    | { kind: 'unable' };

/** Whoever listens: a tab's end of the line, or the page itself. */
export interface Listener {
    postMessage: (heard: Heard) => void;
}

/** The parts of an `EventSource` that are needed. */
export type Source = Pick<EventSource, 'readyState' | 'close'> & {
    addEventListener: (type: string, listen: (event: MessageEvent<string>) => void) => void;
};

const CONNECTING = 0;
const OPEN = 1;
const CLOSED = 2;

/** What the server says to whoever connects. Someone who joins later has to read everything again too. */
export const CONNECTED: Heard = { kind: 'event', data: JSON.stringify({ type: 'connected' }) };

export interface Line {
    join: (listener: Listener) => void;
    leave: (listener: Listener) => void;
}

/** One connection to the feed for everyone who listens. It's only open while someone does. */
export function createLine(open: () => Source, delay = RETRY_DELAY): Line {
    const listeners = new Set<Listener>();
    let source: Source | undefined;
    let retry: ReturnType<typeof setTimeout> | undefined;

    const drafts = createDrafts();

    const tell = (heard: Heard) => listeners.forEach((listener) => listener.postMessage(heard));

    const connect = () => {
        clearTimeout(retry);

        const current = open();

        source = current;
        current.addEventListener('feed', ({ data }) => {
            const whole = drafts.read(data);

            if (whole !== undefined) {
                tell({ kind: 'event', data: whole });
            }
        });
        current.addEventListener('error', () => {
            // Browsers connect again after a drop, but give up after an error response...
            const refused = current.readyState === CLOSED;

            tell({ kind: 'broke', refused });

            if (refused && source === current) {
                clearTimeout(retry);
                retry = setTimeout(connect, delay);
            }
        });
    };

    return {
        join: (listener) => {
            listeners.add(listener);

            if (source?.readyState === OPEN) {
                listener.postMessage(CONNECTED);
            } else if (source?.readyState !== CONNECTING) {
                connect();
            }
        },
        leave: (listener) => {
            listeners.delete(listener);

            if (listeners.size === 0) {
                clearTimeout(retry);
                source?.close();
                source = undefined;
            }
        },
    };
}

export const openSource = () => new EventSource('/feed?additions=true');

/** Where this page makes its own connection, if tabs can't share one. */
const own = createLine(openSource);

/**
 * Listen to the feed until the returned function is called.
 *
 * All tabs share one connection, in a worker. A browser only makes about six to a server without HTTPS, and
 * each tab with its own would soon leave none for the pages themselves.
 */
export function listen(hear: (heard: Exclude<Heard, { kind: 'unable' }>) => void): () => void {
    let stop: (() => void) | undefined;

    const alone = () => {
        const listener: Listener = {
            postMessage: (heard) => heard.kind !== 'unable' && hear(heard),
        };

        own.join(listener);
        stop = () => own.leave(listener);
    };

    const start = () => {
        const port = shareLine(() => {
            stop?.();
            alone();
        });

        if (!port) {
            alone();

            return;
        }

        port.onmessage = ({ data }: MessageEvent<Heard>) => {
            if (data.kind === 'unable') {
                stop?.();
                alone();
            } else {
                hear(data);
            }
        };
        stop = () => {
            port.onmessage = null;
            port.postMessage(LEAVE);
            port.close();
        };
    };

    // Nothing tells the worker that a tab is gone. One that comes back out of the browser's memory joins again...
    const onHide = () => {
        stop?.();
        stop = undefined;
    };
    const onShow = ({ persisted }: PageTransitionEvent) => {
        if (persisted && !stop) {
            start();
        }
    };

    window.addEventListener('pagehide', onHide);
    window.addEventListener('pageshow', onShow);
    start();

    return () => {
        window.removeEventListener('pagehide', onHide);
        window.removeEventListener('pageshow', onShow);
        stop?.();
    };
}

/** What a tab says to the worker when it's done. */
export const LEAVE = 'leave';

/** This tab's end of the line that all share. Not every browser has one, and none for a script of another site. */
function shareLine(onFailed: () => void): MessagePort | undefined {
    if (typeof SharedWorker === 'undefined') {
        return undefined;
    }

    try {
        const worker = new SharedWorker(new URL('./feed.worker.ts', import.meta.url), {
            type: 'module',
        });

        worker.addEventListener('error', onFailed, { once: true });

        return worker.port;
    } catch {
        return undefined;
    }
}
