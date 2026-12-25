import { useSyncExternalStore } from 'react';

import { shrinkAll } from '@/lib/drafts';
import { keep, kept } from '@/lib/kept';

/** What a phone shared with the app. */
export interface Shared {
    text: string;
    files: File[];
}

/** One time someone shared something, as `public/sw.js` keeps it. */
export interface Share extends Shared {
    id: string;
    /** Whoever was signed in when it came. */
    person?: string;
    /** The address of the chat it goes to, once that's chosen. */
    chat?: string;
    /** It was too much, so nothing of it is here. */
    isLeftOut?: boolean;
}

interface Waiting extends Share {
    /** Its files, once they're small enough. */
    ready: Promise<File[]>;
}

/** Everything that waits for someone to choose a chat, in the order it came. */
interface Sharing {
    shares: Share[];
    /** A chat is on its way to the screen, to take it. */
    isOpening: boolean;
    /** Nothing is here yet, but the worker may have something. */
    isLooking: boolean;
}

/** What a page tells the worker, which answers with what it has if there's a port. */
interface Message {
    /** Who's signed in. Empty for nobody. */
    person?: string;
    keep?: Share[];
    /** What's in a chat by now, or not wanted. */
    done?: string[];
}

/** Whether this tab has something that waits, for after it's loaded again. */
const NAME = 'sharing';

/** The worker answers right away. If it doesn't, it's an older one or it broke. */
const PATIENCE = 3000;

/** Whose page this is. Empty for a guest, and missing on a page that's the same for everyone. */
let person: string | undefined;

/** The worker keeps it too, until it's in a chat or dropped. So it survives a load of the page. */
let waiting: Waiting[] = [];
let hasLooked = false;
let sharing: Sharing = { shares: [], isOpening: false, isLooking: true };
const listeners = new Set<() => void>();

function change(next: Waiting[]): void {
    const open = next.filter(({ chat }) => !chat);

    waiting = next;
    sharing = {
        shares: open,
        isOpening: open.length < next.length,
        isLooking: !hasLooked,
    };
    keep('sessionStorage', NAME, next.length > 0 ? 'yes' : '');
    listeners.forEach((listener) => listener());
}

function subscribe(listener: () => void): () => void {
    listeners.add(listener);

    return () => listeners.delete(listener);
}

/** Call it now, and whenever something changes. */
export function watchShares(listener: () => void): () => void {
    listener();

    return subscribe(listener);
}

export function readSharing(): Sharing {
    return sharing;
}

export function useSharing(): Sharing {
    return useSyncExternalStore(subscribe, readSharing, readSharing);
}

export function isSharing(): boolean {
    return waiting.length > 0;
}

/** Say whose page this is. Nothing someone shared is there for anyone else, here or with the worker. */
export function sharesAreFor(next: string): void {
    if (next === person) {
        return;
    }

    person = next;
    tell({ person });

    if (isSharing()) {
        change([]);
    }
}

/** Whoever can take what's shared here, and what they have already. */
export function taker(): { person: string; shares: Share[] } | false {
    return person ? { person, shares: copies() } : false;
}

/** Add to what waits. It's there at once, because making photos smaller can take a while. */
export function receive(shares: Share[]): void {
    const known = new Set(waiting.map(({ id }) => id));
    const fresh = shares
        .filter(({ id }) => !known.has(id))
        .map((share) => ({ ...share, ready: shrinkAll(share.files) }));

    change([...waiting, ...fresh]);

    fresh.forEach(({ id, ready }) => void ready.then((files) => finishFiles(id, files)));
}

/** Show the smaller files. What they belong to may be in a chat by then, or someone else is here. */
function finishFiles(id: string, files: File[]): void {
    if (waiting.some((share) => share.id === id)) {
        change(waiting.map((share) => (share.id === id ? { ...share, files } : share)));
    }
}

/**
 * Give these to a chat, which takes them when it opens. Only what someone saw, because more may have come
 * just now. Says no if there's nothing left to give.
 */
export function chooseChat(chat: string, ids: string[]): boolean {
    const seen = new Set(ids);

    if (!sharing.shares.some(({ id }) => seen.has(id))) {
        return false;
    }

    change(
        waiting.map((share) =>
            seen.has(share.id) ? { ...share, chat: share.chat ?? chat } : share,
        ),
    );

    return true;
}

/** The chat didn't open, so it waits again. */
export function chooseAgain(): void {
    change(waiting.map((share) => ({ ...share, chat: undefined })));
}

/** Take what's for a chat. It's there once. */
export function takeFor(chat: string): { text: string; files: Promise<File[]> } | undefined {
    const taken = waiting.filter((share) => share.chat === chat);

    if (taken.length === 0) {
        return undefined;
    }

    finish(taken);

    return {
        text: taken
            .map(({ text }) => text)
            .filter(Boolean)
            .join('\n\n'),
        files: Promise.all(taken.map(({ ready }) => ready)).then((files) => files.flat()),
    };
}

/** They don't want to share it after all. */
export function drop(): void {
    finish(waiting);
}

/** They don't want this one. What was too much only matters next to something that isn't. */
export function remove(id: string): void {
    const others = waiting.filter((share) => share.id !== id);

    finish(
        others.every(({ isLeftOut }) => isLeftOut)
            ? waiting
            : waiting.filter((share) => share.id === id),
    );
}

function finish(done: Waiting[]): void {
    const ids = new Set(done.map(({ id }) => id));

    change(waiting.filter(({ id }) => !ids.has(id)));
    tell({ done: [...ids] });
}

/** Give the worker what waits once more. It forgets after a while, and browsers stop it when it's idle. */
export function handOver(): void {
    if (waiting.length > 0) {
        tell({ keep: copies() });
    }
}

/** What can be sent to the worker. */
function copies(): Share[] {
    return waiting.map(({ id, text, files, chat, isLeftOut }) => ({
        id,
        person,
        text,
        files,
        chat,
        isLeftOut,
    }));
}

/** Go on with what waited in this tab before it was loaded again. Called once, before the first page. */
export function resumeSharing(): void {
    if (kept('sessionStorage', NAME)) {
        void lookForShares();
    }
}

/**
 * The browser had set this page aside, and someone came back to it. What it had may be in a chat by now,
 * so only the worker knows what still waits.
 */
export function shareAgain(): void {
    hasLooked = false;
    change([]);
    void lookForShares();
}

let looking: Promise<void> | undefined;

/** Ask the worker what waits. */
export function lookForShares(): Promise<void> {
    looking ??= look().finally(() => {
        looking = undefined;
    });

    return looking;
}

async function look(): Promise<void> {
    const asked = person;
    const found = asked ? await ask({ person: asked }) : [];

    hasLooked = true;
    // Someone else may be here by now, and a chat that isn't open won't take it...
    receive(
        person === asked
            ? found.map((share) => ({
                  ...share,
                  chat: share.chat === window.location.pathname ? share.chat : undefined,
              }))
            : [],
    );
}

function ask(message: Message): Promise<Share[]> {
    return new Promise((resolve) => {
        const { port1, port2 } = new MessageChannel();
        const end = (found: Share[] = []) => {
            clearTimeout(timer);
            port1.close();
            resolve(found);
        };
        const timer = setTimeout(end, PATIENCE);

        port1.addEventListener('message', ({ data }: MessageEvent<Share[]>) => end(data));
        port1.start();

        if (!tell(message, [port2])) {
            end();
        }
    });
}

/** Says no in a browser that has no workers here. */
function tell(message: Message, ports: MessagePort[] = []): boolean {
    const workers = globalThis.navigator?.serviceWorker;

    if (workers?.controller) {
        workers.controller.postMessage(message, ports);
    } else {
        // It isn't in charge of the first page, nor of one that was loaded past the cache...
        void workers
            ?.getRegistration()
            .then((found) => found?.active?.postMessage(message, ports))
            .catch(() => undefined);
    }

    return Boolean(workers);
}
