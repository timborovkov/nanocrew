import { router } from '@inertiajs/react';
import { useEffect } from 'react';

import { COMMENT_PROPS } from '@/lib/comments';
import { createReloader } from '@/lib/feed';
import { createLine } from '@/lib/feed-line';
import type { Heard } from '@/lib/feed-line';
import type { FeedEvent } from '@/lib/types';

/**
 * Read all of the page again, where they are in it, and leave it if they may not be here any more.
 *
 * Whoever types something mustn't be able to hold this off, and it mustn't end a save that's on its way.
 */
export function lookAgain(): void {
    router.visit(window.location.pathname + window.location.search, {
        replace: true,
        preserveState: true,
        preserveScroll: true,
        async: true,
        // The server is only away for a moment, and everything is read again once it's back...
        onHttpException: ({ status }) => status < 500,
        onNetworkError: () => false,
    });
}

/**
 * Keep a guest's page up to date, and end it once they may not be here any more.
 *
 * It's only connected while it can be seen, because browsers make few connections to a server without HTTPS.
 * Everything is read again when it connects, so nothing is missed meanwhile.
 */
export function useGuestFeed(address: string): void {
    useEffect(() => {
        const line = createLine(() => new EventSource(`${address}/feed`));
        const data = createReloader(() => ({ only: ['artifactData'] }));
        const chat = createReloader(() => ({ only: ['guestChat'] }));
        const comments = createReloader(() => ({ only: COMMENT_PROPS }));
        const all = createReloader(() => ({
            only: [
                'page',
                'app',
                'shown',
                'versions',
                'guest',
                'guestChat',
                'managed',
                'artifactData',
                ...COMMENT_PROPS,
            ],
        }));
        const receive = ({ type }: FeedEvent) => {
            if (type === 'guests_changed') {
                lookAgain();
            } else if (type === 'artifact_data_changed') {
                data.request();
            } else if (type === 'comments_changed') {
                comments.request();
            } else if (type === 'guest_chat_changed') {
                chat.request();
            } else {
                all.request();
            }
        };

        const listener = {
            postMessage: (heard: Heard) => {
                if (heard.kind === 'event') {
                    receive(JSON.parse(heard.data) as FeedEvent);
                } else if (heard.kind === 'broke' && heard.refused) {
                    lookAgain();
                }
            },
        };

        const follow = () => {
            line.leave(listener);

            if (document.visibilityState === 'visible') {
                line.join(listener);
            }
        };

        follow();
        document.addEventListener('visibilitychange', follow);

        return () => {
            document.removeEventListener('visibilitychange', follow);
            line.leave(listener);
            data.stop();
            chat.stop();
            comments.stop();
            all.stop();
        };
    }, [address]);
}
