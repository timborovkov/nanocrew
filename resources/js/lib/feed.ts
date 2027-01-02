import type { ReloadOptions } from '@inertiajs/core';
import { useEffect, useSyncExternalStore } from 'react';

import { COMMENT_PROPS } from '@/lib/comments';
import type { ArtifactComments } from '@/lib/comments';
import { DATA_PROPS } from '@/lib/artifact-data';
import type { ArtifactData } from '@/lib/artifact-data';
import type { Kind } from '@/lib/artifacts';
import { isSideChat } from '@/lib/side-chats';
import { listen } from '@/lib/feed-line';
import { checkConnection } from '@/lib/online';
import { oncePerFrame } from '@/lib/once-per-frame';
import type { Draft, FeedEvent, Subagent } from '@/lib/types';
import { whenQuiet } from '@/lib/typing';
import { reloadUnsaved } from '@/lib/unsaved';

const RELOAD_DELAY = 80;

/**
 * What loads again can change a lot of the page, and nobody sees a letter they typed until that's drawn. So
 * it waits until someone has stopped typing for this long, or for `LONGEST_WAIT` if they don't. People often
 * take half a second between two words, and go on right when the answer would come.
 */
const PAUSE = 800;
const LONGEST_WAIT = 4000;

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
const extras = new Map<Reloader, string>();

/** Props that can take a while to read, so they only load again when what they show changes. */
interface Watch {
    props: readonly string[];
    /** The lists they read. Without this, any. */
    lists?: readonly number[];
    page?: number;
    /** The space whose tasks they read. */
    tasks?: number;
    /** The artifact whose saved data they are. */
    remembered?: number;
    /** The artifact whose guests they say. */
    shared?: number;
    /** The artifact whose comments they are. */
    commented?: number;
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
    const receive = (event: FeedEvent) => {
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

        if (event.type === 'artifact_data_changed') {
            [...watches]
                .filter(({ remembered }) => remembered === event.page_id)
                .forEach(({ props }) => live.request(props));

            return;
        }

        if (event.type === 'guests_changed' || event.type === 'guest_chat_changed') {
            [...watches]
                .filter(({ shared }) => shared === event.page_id)
                .forEach(({ props }) => live.request(props));

            return;
        }

        if (event.type === 'comments_changed') {
            [...watches]
                .filter(({ commented }) => commented === event.page_id)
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

        const untouched = untouchedBy(event, location.pathname);

        live.request(LIVE_PROPS.filter((prop) => !untouched.has(prop)));
        extras.forEach((prop, extra) => {
            if (!untouched.has(prop)) {
                extra.request();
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

    const stopListening = listen((heard) => {
        if (heard.kind === 'event') {
            receive(JSON.parse(heard.data) as FeedEvent);

            return;
        }

        void checkConnection();

        // They may be logged out...
        if (heard.refused) {
            live.request(LIVE_PROPS);
        }
    });

    return () => {
        window.removeEventListener('popstate', readAll);
        stopListening();
        live.stop();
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
    reload: (options: ReloadOptions) => void = reloadUnsaved,
): Reloader {
    let timer: ReturnType<typeof setTimeout> | undefined;
    let stopWaiting: (() => void) | undefined;
    let loading = false;
    let again = false;
    let cancel: (() => void) | undefined;

    const load = () => {
        stopWaiting = undefined;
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
    };

    const request = () => {
        if (loading) {
            again = true;

            return;
        }

        // One that waits already loads everything that's asked for until then...
        if (stopWaiting) {
            return;
        }

        timer ??= setTimeout(() => {
            timer = undefined;
            stopWaiting = whenQuiet(load, PAUSE, LONGEST_WAIT);
        }, RELOAD_DELAY);
    };

    return {
        request,
        stop: () => {
            clearTimeout(timer);
            // Or the next layout, which uses the same one, would wait for this forever...
            timer = undefined;
            stopWaiting?.();
            stopWaiting = undefined;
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

        return { only, ...(lists && { data: { touched: lists } }) };
    });

    return {
        stop,
        request: (names: readonly string[], list?: number) => {
            names.forEach((name) => props.add(name));

            if (list !== undefined) {
                touched?.add(list);
            } else if (names.some((name) => !LIVE_PROPS.includes(name))) {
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

/** Load an artifact again once its guests are others, or may do something else. */
export function useGuestProps(page: number): void {
    useEffect(() => {
        // No lists, or it would also load again for each of those...
        const watch = { props: GUEST_PROPS, lists: [], shared: page };
        watches.add(watch);

        return () => {
            watches.delete(watch);
        };
    }, [page]);
}

/**
 * What an artifact remembers, loaded again once any of it changes. An answer about the one that was open before
 * it may still come, or one from when none was open, and then this asks for its own.
 */
export function useArtifactData(
    { id: page, kind }: { id: number; kind: Kind },
    data: ArtifactData | null,
): ArtifactData | undefined {
    const own = data?.page === page ? data : undefined;
    const isMissing = kind === 'html' && !own;

    useEffect(() => {
        // No lists, or it would also load again for each of those...
        const watch = { props: DATA_PROPS, lists: [], remembered: page };
        watches.add(watch);

        return () => {
            watches.delete(watch);
        };
    }, [page]);
    useEffect(() => {
        if (isMissing) {
            live.request(DATA_PROPS);
        }
        // Another one that's wrong may come after the first...
    }, [isMissing, data]);

    return own;
}

/** The comments on the artifact that's open, in the same way. */
export function useArtifactComments(
    page: number,
    comments: ArtifactComments | null,
): ArtifactComments | undefined {
    const own = comments?.page === page ? comments : undefined;
    const isMissing = !own;

    useEffect(() => {
        const watch = { props: COMMENT_PROPS, lists: [], commented: page };
        watches.add(watch);

        return () => {
            watches.delete(watch);
        };
    }, [page]);
    useEffect(() => {
        if (isMissing) {
            live.request(COMMENT_PROPS);
        }
    }, [isMissing, comments]);

    return own;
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
        const reload = createReloader(() => ({ only: [prop], data: query }));

        extras.set(reload, prop);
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

/** An artifact that's open, on its own or beside the chat. */
const GUEST_PROPS = ['page', 'artifact'];

const BESIDE_CHAT = ['artifact', 'views', 'openedFile', ...DATA_PROPS, ...COMMENT_PROPS];

const LIVE_PROPS = [
    'space',
    'spaces',
    'nanos',
    'crew',
    'setup',
    'wasAnswered',
    'groups',
    'pinnedPages',
    'archived',
    'toApprove',
    'approvals',
    'chat',
    'services',
    'nano',
    'sideChat',
    'memories',
    'memoryFitsShared',
    'accountApprovalMode',
    'hasTelegram',
    'mayDelete',
    'mayManage',
    'isShared',
    'approvalModel',
    'pictureModel',
    'approvalRules',
    'group',
    'groupChat',
    'subagent',
    'openedCoding',
    'pull',
    'pages',
    'page',
    'app',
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
    'toReplace',
    'plans',
    'members',
    'invites',
    'places',
    'backups',
];

/**
 * What's about one nano, on its own page. Another nano's work never changes it.
 *
 * Whatever does change one of these, or of `ACCOUNT_PROPS`, says so with an event of its own. If you aren't
 * sure, leave it out.
 */
const OWN_PROPS = [
    'nano',
    'sideChat',
    'memories',
    'nanoUsage',
    'nanoSpent',
    'tidyings',
    'computer',
    'mayDelete',
    'isShared',
];

/** What no nano's work changes, on any page. */
const ACCOUNT_PROPS = [
    'members',
    'invites',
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
    'pushDevices',
    'thisDevice',
    'privateNotifications',
    'passkeys',
    'devices',
    'currentDevice',
    'hasPassword',
    'sso',
    'backups',
];

/** What an event can't have changed on the page at a path, so it isn't read again. */
export function untouchedBy(event: FeedEvent, path: string): ReadonlySet<string> {
    if (event.type !== 'changed') {
        return NOTHING;
    }

    // Which nano another chat is with isn't in its address, so it may be this one...
    if (isSideChat(path)) {
        return UNTOUCHED;
    }

    const shown = nanoAt(path);

    // Other pages can be about a nano too, but don't say which in their address...
    return shown === undefined || shown === event.nano_id ? UNTOUCHED : UNTOUCHED_ELSEWHERE;
}

const NOTHING: ReadonlySet<string> = new Set();
const UNTOUCHED: ReadonlySet<string> = new Set(ACCOUNT_PROPS);
const UNTOUCHED_ELSEWHERE: ReadonlySet<string> = new Set([...ACCOUNT_PROPS, ...OWN_PROPS]);

/** Which nano's page an address is, if it's one. */
function nanoAt(path: string): number | undefined {
    const [, id] = /^\/nanos\/(\d+)(\/|$)/.exec(path) ?? [];

    return id === undefined ? undefined : Number(id);
}

function subscribe(listener: () => void): () => void {
    listeners.add(listener);

    return () => listeners.delete(listener);
}

interface Writer {
    nano_id: number;
    group_id?: number | null;
    side_chat_id?: number | null;
    subagent_id?: number | null;
}

/** Which chat someone writes in, as one key. */
export function draftKey(writer: Writer): string {
    const { nano_id: nano, group_id: group, side_chat_id: chat, subagent_id: subagent } = writer;

    if (subagent) {
        return `subagent/${subagent}`;
    }

    return chat ? `chat/${chat}` : `${nano}/${group ?? ''}`;
}

function useDraftOf(key: string): Draft | undefined {
    return useSyncExternalStore(
        subscribe,
        () => drafts.get(key),
        () => undefined,
    );
}

/** What a nano is writing right now in its main chat or another one, as streamed to this page. */
export function useDraft(nanoId: number, sideChat?: { id: number } | null): Draft | undefined {
    return useDraftOf(draftKey({ nano_id: nanoId, side_chat_id: sideChat?.id }));
}

/** The same for one subagent. */
export function useSubagentDraft({ id, nano_id: nanoId }: Pick<Subagent, 'id' | 'nano_id'>) {
    return useDraftOf(draftKey({ nano_id: nanoId, subagent_id: id }));
}

/** The same for everyone in a group. Returns a function that finds one nano's draft. */
export function useGroupDrafts(groupId: number): (nanoId: number) => Draft | undefined {
    const current = useSyncExternalStore(
        subscribe,
        () => drafts,
        () => drafts,
    );

    return (nanoId) => current.get(draftKey({ nano_id: nanoId, group_id: groupId }));
}
