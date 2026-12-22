import { router } from '@inertiajs/react';
import { useCallback, useEffect, useSyncExternalStore } from 'react';

import type { Draft, FeedEvent } from '@/lib/types';

const RELOAD_DELAY = 80;
const RETRY_DELAY = 3000;

const drafts = new Map<number, Draft>();
const listeners = new Set<() => void>();

/**
 * Keep the page up to date with the server. Mounted once, by the layout.
 *
 * Saved data always comes from the server as props. The feed only says when to read it again, so
 * a missed event is fixed by the next one. New slices add their live props to `LIVE_PROPS`.
 */
export function useFeed(): void {
    useEffect(openFeed, []);
}

/** Connect, and stay connected until the returned function is called. */
function openFeed(): () => void {
    let source: EventSource;
    let retry: ReturnType<typeof setTimeout> | undefined;

    const receive = (message: MessageEvent<string>) => {
        const event = JSON.parse(message.data) as FeedEvent;

        if (event.type === 'draft') {
            drafts.set(event.nano_id, event.draft);
            notify();

            return;
        }

        // Draft versions start over with the server, so old ones mean nothing now...
        if (event.type === 'connected') {
            drafts.clear();
            notify();
        }

        reload.request();
    };

    const connect = () => {
        source = new EventSource('/feed');
        source.addEventListener('feed', receive);
        source.addEventListener('error', () => {
            // Browsers reconnect after a drop, but give up after an error response...
            if (source.readyState === EventSource.CLOSED) {
                retry = setTimeout(connect, RETRY_DELAY);
                reload.request();
            }
        });
    };

    connect();

    return () => {
        clearTimeout(retry);
        reload.stop();
        source.close();
    };
}

/** Reloads the live props one at a time, so an older answer never lands after a newer one. */
function createReloader() {
    let timer: ReturnType<typeof setTimeout> | undefined;
    let loading = false;
    let again = false;

    const request = () => {
        if (loading) {
            again = true;

            return;
        }

        timer ??= setTimeout(() => {
            timer = undefined;
            loading = true;
            router.reload({
                only: [...LIVE_PROPS, ...extraProps.keys()],
                data: Object.assign({}, ...extraProps.values()) as Record<string, string>,
                preserveUrl: true,
                onFinish: () => {
                    loading = false;

                    if (again) {
                        again = false;
                        request();
                    }
                },
            });
        }, RELOAD_DELAY);
    };

    return { request, stop: () => clearTimeout(timer) };
}

const reload = createReloader();

/** Props that are only live while something on the page shows them, with the query they need. */
const extraProps = new Map<string, Record<string, string>>();

/** Keep an optional prop up to date for as long as this is mounted. */
export function useLiveProp(prop: string, query: Record<string, string>): void {
    useEffect(() => {
        extraProps.set(prop, query);
        reload.request();

        return () => {
            extraProps.delete(prop);
        };
    }, [prop, query]);
}

function notify(): void {
    listeners.forEach((listener) => listener());
}

const LIVE_PROPS = ['crew', 'chat', 'nano'];

function subscribe(listener: () => void): () => void {
    listeners.add(listener);

    return () => listeners.delete(listener);
}

/** What a nano is writing right now, as streamed to this page. */
export function useDraft(nanoId: number): Draft | undefined {
    const read = useCallback(() => drafts.get(nanoId), [nanoId]);

    return useSyncExternalStore(subscribe, read, () => undefined);
}
