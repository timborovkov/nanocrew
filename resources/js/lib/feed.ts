import { router } from '@inertiajs/react';
import { useCallback, useEffect, useSyncExternalStore } from 'react';

import type { Draft, FeedEvent } from '@/lib/types';

const RELOAD_DELAY = 80;

const drafts = new Map<number, Draft>();
const listeners = new Set<() => void>();

/**
 * Keep the page up to date with the server. Mounted once, by the layout.
 *
 * Saved data always comes from the server as props. The feed only says when to read it again, so
 * a missed event is fixed by the next one. New slices add their live props to `LIVE_PROPS`.
 */
export function useFeed(): void {
    useEffect(() => {
        const source = new EventSource('/feed');
        let timer: ReturnType<typeof setTimeout> | undefined;

        const reload = () => {
            timer ??= setTimeout(() => {
                timer = undefined;
                router.reload({ only: LIVE_PROPS });
            }, RELOAD_DELAY);
        };

        const receive = (message: MessageEvent<string>) => {
            const event = JSON.parse(message.data) as FeedEvent;

            if (event.type === 'draft') {
                drafts.set(event.nano_id, event.draft);
                listeners.forEach((listener) => listener());
            } else {
                reload();
            }
        };

        source.addEventListener('feed', receive);

        return () => {
            clearTimeout(timer);
            source.close();
        };
    }, []);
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
