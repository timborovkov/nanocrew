import type { ReloadOptions } from '@inertiajs/core';
import { router } from '@inertiajs/react';
import { useEffect, useSyncExternalStore } from 'react';

import { checkConnection } from '@/lib/online';
import { oncePerFrame } from '@/lib/once-per-frame';
import type { Draft, FeedEvent, Subagent } from '@/lib/types';

const RELOAD_DELAY = 80;
const RETRY_DELAY = 3000;

/** What nanos and their subagents are writing, by who and where. Replaced on every change, so React sees it. */
let drafts: ReadonlyMap<string, Draft> = new Map();
const listeners = new Set<() => void>();

/** Drafts that aren't shown yet. A newer one takes the place of an older one. */
const arrived = new Map<string, Draft>();

/** Where drawing one takes longer than the next needs to come, they would pile up and freeze the page. */
const showArrived = oncePerFrame(() => {
    drafts = new Map([...drafts, ...arrived]);
    arrived.clear();
    notify();
});

/** What reloads the props that only some pages show, next to the ones that are always live. */
const extras = new Set<Reloader>();

/** Props that can take a while to read, so they only load again when what they show changes. */
interface Watch {
    props: readonly string[];
    /** The lists they read. Without this, any. */
    lists?: readonly number[];
    page?: number;
    /** The space whose tasks they read. */
    tasks?: number;
}

const watches = new Set<Watch>();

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
            arrived.set(draftKey(event), event.draft);
            showArrived();

            return;
        }

        if (event.type === 'list_changed') {
            [...watches]
                .filter(({ lists }) => lists?.includes(event.list_id) ?? true)
                .forEach(({ props }) => live.request(props, event.list_id));

            return;
        }

        if (event.type === 'page_changed') {
            [...watches]
                .filter(({ page }) => page === event.page_id)
                .forEach(({ props }) => live.request(props));

            return;
        }

        if (event.type === 'tasks_changed') {
            [...watches]
                .filter(({ tasks }) => tasks === event.space_id)
                .forEach(({ props }) => live.request(props));

            return;
        }

        // Draft versions start over with the server, so old ones mean nothing now...
        if (event.type === 'connected') {
            arrived.clear();
            drafts = new Map();
            notify();
            readWatched();
        }

        live.request(LIVE_PROPS);
        extras.forEach((extra) => extra.request());
    };

    const connect = () => {
        source = new EventSource('/feed');
        source.addEventListener('feed', receive);
        source.addEventListener('error', () => {
            void checkConnection();

            // Browsers reconnect after a drop, but give up after an error response...
            if (source.readyState === EventSource.CLOSED) {
                retry = setTimeout(connect, RETRY_DELAY);
                live.request(LIVE_PROPS);
            }
        });
    };

    // Going back shows a page as it was then...
    const readAll = () => {
        live.request(LIVE_PROPS);
        // What was open beside the chat isn't on the screen yet, so nothing watches it...
        live.request(BESIDE_CHAT);
        readWatched();
    };

    window.addEventListener('popstate', readAll);
    connect();

    return () => {
        window.removeEventListener('popstate', readAll);
        clearTimeout(retry);
        live.stop();
        source.close();
    };
}

interface Reloader {
    request: () => void;
    stop: () => void;
}

function readWatched(): void {
    watches.forEach(({ props }) => live.request(props));
}

/** Reloads some props one at a time, so an older answer never lands after a newer one. */
export function createReloader(
    options: () => ReloadOptions,
    reload: (options: ReloadOptions) => void = (all) => router.reload(all),
): Reloader {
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
            reload({
                ...options(),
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
            // Or the next layout, which uses the same one, would wait for this forever...
            timer = undefined;
            again = false;
            cancel?.();
        },
    };
}

const live = createLive();

/** The one that reloads what's always live and what reads lists, all of what's asked for at once. */
function createLive() {
    let props = new Set<string>();
    /** The lists that changed, as long as nobody asked for more than what those are part of. */
    let touched: Set<number> | undefined = new Set();

    const { request, stop } = createReloader(() => {
        const only = [...props];
        const lists = [...(touched ?? [])].join(',');

        props = new Set();
        touched = new Set();

        return { only, ...(lists && { data: { touched: lists }, preserveUrl: true }) };
    });

    return {
        stop,
        request: (names: readonly string[], list?: number) => {
            names.forEach((name) => props.add(name));

            if (list !== undefined) {
                touched?.add(list);
            } else if (names !== LIVE_PROPS) {
                touched = undefined;
            }

            request();
        },
    };
}

/** Load props that read lists again once one of those changes, or the page itself. */
export function useListProps(
    props: readonly string[],
    lists?: readonly number[],
    page?: number,
): void {
    const ids = lists?.join(',');

    useEffect(() => {
        const watch = { props, lists: ids?.split(',').filter(Boolean).map(Number), page };
        watches.add(watch);

        return () => {
            watches.delete(watch);
        };
    }, [props, ids, page]);
}

/** Load props that read the tasks of a space again once one of those changes. */
export function useTaskProps(props: readonly string[], space: number): void {
    useEffect(() => {
        // No lists, or it would also load again for each of those...
        const watch = { props, lists: [], tasks: space };
        watches.add(watch);

        return () => {
            watches.delete(watch);
        };
    }, [props, space]);
}

/** Load a prop that only comes when it's asked for, and again once one of these lists changes. */
export function useOptionalListProp(props: readonly string[], lists: readonly number[]): void {
    const isNeeded = lists.length > 0;

    useListProps(props, lists);
    useEffect(() => {
        if (isNeeded) {
            live.request(props);
        }
    }, [props, isNeeded]);
}

/**
 * Keep an optional prop up to date for as long as this is mounted. It loads apart from everything
 * else, so a slow one never holds up the chat.
 */
export function useLiveProp(prop: string, query: Record<string, string>): void {
    useEffect(() => {
        const reload = createReloader(() => ({ only: [prop], data: query, preserveUrl: true }));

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

const BESIDE_CHAT = ['artifact', 'views', 'openedFile'];

const LIVE_PROPS = [
    'space',
    'spaces',
    'nanos',
    'crew',
    'setup',
    'wasAnswered',
    'groups',
    'archived',
    'toApprove',
    'approvals',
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
    'subagent',
    'pull',
    'pages',
    'page',
    'shown',
    'versions',
    'lists',
    'skills',
    'starters',
    'nanosLearn',
    'nanosTidy',
    'reports',
    'about',
    'takesReports',
    'logins',
    'paymentCards',
    'coding',
    'signed_in',
    'workplaces',
    'computers',
    'telegramBot',
    'telegramAccount',
    'slackApp',
    'slackAccount',
    'whatsappApp',
    'whatsappAccount',
    'teamsApp',
    'teamsAccount',
    'larkApp',
    'larkAccount',
    'smsApp',
    'smsAccount',
    'mailbox',
    'mailAccount',
    'mailCode',
    'pushDevices',
    'thisDevice',
    'privateNotifications',
    'passkeys',
    'devices',
    'currentDevice',
    'hasPassword',
    'sso',
    'connections',
    'servers',
    'server',
    'tools',
    'nanoUsage',
    'nanoSpent',
    'spending',
    'onHold',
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

interface Writer {
    nano_id: number;
    group_id: number | null;
    subagent_id: number | null;
}

function draftKey({ nano_id: nano, group_id: group, subagent_id: subagent }: Writer): string {
    return subagent === null ? `${nano}/${group ?? ''}` : `subagent/${subagent}`;
}

function useDraftOf(key: string): Draft | undefined {
    return useSyncExternalStore(
        subscribe,
        () => drafts.get(key),
        () => undefined,
    );
}

/** What a nano is writing in its own chat right now, as streamed to this page. */
export function useDraft(nanoId: number): Draft | undefined {
    return useDraftOf(draftKey({ nano_id: nanoId, group_id: null, subagent_id: null }));
}

/** The same for one subagent. */
export function useSubagentDraft({ id, nano_id: nanoId }: Pick<Subagent, 'id' | 'nano_id'>) {
    return useDraftOf(draftKey({ nano_id: nanoId, group_id: null, subagent_id: id }));
}

/** The same for everyone in a group. Returns a function that finds one nano's draft. */
export function useGroupDrafts(groupId: number): (nanoId: number) => Draft | undefined {
    const current = useSyncExternalStore(
        subscribe,
        () => drafts,
        () => drafts,
    );

    return (nanoId) =>
        current.get(draftKey({ nano_id: nanoId, group_id: groupId, subagent_id: null }));
}
