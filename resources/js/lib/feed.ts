import type { ReloadOptions } from '@inertiajs/core';
import { router } from '@inertiajs/react';
import { useCallback, useEffect, useSyncExternalStore } from 'react';

import type { Draft, FeedEvent } from '@/lib/types';

const RELOAD_DELAY = 80;
const RETRY_DELAY = 3000;

/** What nanos are writing, by nano and chat. Replaced on every change, so React sees it. */
let drafts: ReadonlyMap<string, Draft> = new Map();
const listeners = new Set<() => void>();

/** What reloads the props that only some pages show, next to the ones that are always live. */
const extras = new Set<Reloader>();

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
    const reload = createReloader({ only: LIVE_PROPS });
    let source: EventSource;
    let retry: ReturnType<typeof setTimeout> | undefined;

    const receive = (message: MessageEvent<string>) => {
        const event = JSON.parse(message.data) as FeedEvent;

        if (event.type === 'draft') {
            drafts = new Map(drafts).set(draftKey(event.nano_id, event.group_id), event.draft);
            notify();

            return;
        }

        // Draft versions start over with the server, so old ones mean nothing now...
        if (event.type === 'connected') {
            drafts = new Map();
            notify();
        }

        reload.request();
        extras.forEach((extra) => extra.request());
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

    // Going back shows a page as it was then...
    window.addEventListener('popstate', reload.request);
    connect();

    return () => {
        window.removeEventListener('popstate', reload.request);
        clearTimeout(retry);
        reload.stop();
        source.close();
    };
}

interface Reloader {
    request: () => void;
    stop: () => void;
}

/** Reloads some props one at a time, so an older answer never lands after a newer one. */
function createReloader(options: ReloadOptions): Reloader {
    let timer: ReturnType<typeof setTimeout> | undefined;
    let loading = false;
    let again = false;
    let cancel: (() => void) | undefined;

    const request = () => {
        if (loading) {
            again = true;

            return;
        }

        timer ??= setTimeout(() => {
            timer = undefined;
            loading = true;
            router.reload({
                ...options,
                onCancelToken: (token) => {
                    cancel = token.cancel;
                },
                onFinish: () => {
                    loading = false;
                    cancel = undefined;

                    if (again) {
                        again = false;
                        request();
                    }
                },
            });
        }, RELOAD_DELAY);
    };

    return {
        request,
        stop: () => {
            clearTimeout(timer);
            again = false;
            cancel?.();
        },
    };
}

/**
 * Keep an optional prop up to date for as long as this is mounted. It loads apart from everything
 * else, so a slow one never holds up the chat.
 */
export function useLiveProp(prop: string, query: Record<string, string>): void {
    useEffect(() => {
        const reload = createReloader({ only: [prop], data: query, preserveUrl: true });

        extras.add(reload);
        reload.request();

        return () => {
            extras.delete(reload);
            reload.stop();
        };
    }, [prop, query]);
}

function notify(): void {
    listeners.forEach((listener) => listener());
}

const LIVE_PROPS = [
    'space',
    'spaces',
    'nanos',
    'crew',
    'groups',
    'archived',
    'chat',
    'services',
    'nano',
    'memories',
    'memoryFitsShared',
    'accountApprovalMode',
    'mayDelete',
    'mayManage',
    'isShared',
    'approvalModel',
    'approvalRules',
    'group',
    'groupChat',
    'pages',
    'page',
    'shown',
    'versions',
    'skills',
    'starters',
    'telegramBot',
    'telegramAccount',
    'pushDevices',
    'thisDevice',
    'privateNotifications',
    'connections',
    'nanoUsage',
    'plans',
    'members',
    'invites',
    'places',
    'backups',
];

function subscribe(listener: () => void): () => void {
    listeners.add(listener);

    return () => listeners.delete(listener);
}

function draftKey(nanoId: number, groupId: number | null): string {
    return `${nanoId}/${groupId ?? ''}`;
}

/** What a nano is writing in its own chat right now, as streamed to this page. */
export function useDraft(nanoId: number): Draft | undefined {
    const read = useCallback(() => drafts.get(draftKey(nanoId, null)), [nanoId]);

    return useSyncExternalStore(subscribe, read, () => undefined);
}

/** The same for everyone in a group. Returns a function that finds one nano's draft. */
export function useGroupDrafts(groupId: number): (nanoId: number) => Draft | undefined {
    const current = useSyncExternalStore(
        subscribe,
        () => drafts,
        () => drafts,
    );

    return (nanoId) => current.get(draftKey(nanoId, groupId));
}
