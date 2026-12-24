import { router } from '@inertiajs/react';
import { useSyncExternalStore } from 'react';

import { currentWork, mayLeave } from '@/lib/busy';
import { isSignedIn } from '@/lib/goingBack';
import { isInstalled } from '@/lib/install';
import { forgetShared, receive } from '@/lib/share';
import type { Shared } from '@/lib/share';

/** What `public/sw.js` asks a page. */
type Question = 'where' | { open: string } | { share: Shared };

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

    // Once the page itself is there, because that's what someone waits for...
    window.addEventListener('load', () => {
        serviceWorker.register('/sw.js').catch(() => undefined);
    });
}

function answer(question: Question): unknown {
    if (question === 'where') {
        return { href: window.location.href, isFree: mayLeave(currentWork()) };
    }

    if ('open' in question) {
        openHere(question.open);

        return 'going';
    }

    // Only Android shares into the window that's open. Elsewhere it's a new one, that needs a page. And
    // whoever signs in next may be someone else...
    if (!isSignedIn() || !isInstalled() || !navigator.userAgent.includes('Android')) {
        return 'no';
    }

    void receive(question.share).then(() => {
        if (!isSignedIn()) {
            forgetShared();

            return;
        }

        // The files picked in a chat stay there meanwhile...
        if (window.location.pathname !== '/share' && mayLeave(currentWork(), true)) {
            router.visit('/share');
        }
    });

    return 'taken';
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

/** Where a notification goes, if that has to wait for them. */
export function useHeld(): string | undefined {
    return useSyncExternalStore(
        (listener) => {
            listeners.add(listener);

            return () => listeners.delete(listener);
        },
        () => held,
        () => undefined,
    );
}
