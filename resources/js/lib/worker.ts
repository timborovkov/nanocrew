import { router } from '@inertiajs/react';
import { useSyncExternalStore } from 'react';

import { currentWork, isIdle, mayLeave } from '@/lib/busy';
import { isInstalled } from '@/lib/install';
import { handOver, receive, taker } from '@/lib/share';
import type { Share } from '@/lib/share';

/** What `public/sw.js` asks a page. */
type Question = 'where' | 'takes' | { open: string } | { share: Share };

/** The page of a notification someone chose, while they're in the middle of something here. */
let held: string | undefined;
const listeners = new Set<() => void>();

function hold(next: string | undefined): void {
    held = next;
    listeners.forEach((listener) => listener());
}

/** Whoever only has a link to a page isn't offered the app, and gets no worker. */
export function isForMembers(path: string): boolean {
    return !path.startsWith('/p/');
}

/**
 * Let `public/sw.js` stand by, for a page to show without a connection and for what a phone shares.
 * Browsers only have one over HTTPS or on localhost.
 */
export function startWorker(): void {
    const { serviceWorker } = navigator;

    if (!serviceWorker) {
        return;
    }

    serviceWorker.addEventListener('message', ({ data, ports }: MessageEvent<Question>) => {
        ports[0]?.postMessage(answer(data));
    });
    router.on('navigate', () => hold(undefined));
    // After a deploy, any visit may load the whole page...
    router.on('before', ({ detail: { visit } }) => {
        if (!visit.async) {
            handOver();
        }
    });
    // Or someone loads it again...
    window.addEventListener('pagehide', handOver);

    // Once the page itself is there, because that's what someone waits for...
    window.addEventListener('load', () => {
        serviceWorker.register('/sw.js').catch(() => undefined);
    });
}

function answer(question: Question): unknown {
    if (question === 'where') {
        return { href: window.location.href, isFree: mayLeave(currentWork()) };
    }

    if (question === 'takes') {
        return takesShares() && taker();
    }

    if ('open' in question) {
        openHere(question.open);

        return 'going';
    }

    if (!takesShares() || !taker()) {
        return 'no';
    }

    receive([question.share]);

    if (window.location.pathname !== '/share' && isIdle(currentWork())) {
        router.visit('/share');
    }

    return 'taken';
}

/** Only Android shares into the window that's open. Elsewhere it's a new one, that needs a page. */
function takesShares(): boolean {
    return isInstalled() && navigator.userAgent.includes('Android');
}

function openHere(url: string): void {
    if (url === window.location.href) {
        return;
    }

    if (mayLeave(currentWork())) {
        router.visit(url);
    } else {
        hold(url);
    }
}

function subscribe(listener: () => void): () => void {
    listeners.add(listener);

    return () => listeners.delete(listener);
}

/** Where a notification goes, if that has to wait for them. */
export function useHeld(): string | undefined {
    return useSyncExternalStore(
        subscribe,
        () => held,
        () => undefined,
    );
}
