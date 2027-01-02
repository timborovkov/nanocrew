import { router, usePage } from '@inertiajs/react';
import { useEffect, useState, useSyncExternalStore } from 'react';

import { isInstalled, useInstall } from '@/lib/install';
import type { Way } from '@/lib/install';
import { keep, kept } from '@/lib/kept';
import type { Support } from '@/lib/push';
import type { SharedProps } from '@/lib/types';
import { usePermission, usePushSupport, useTurnOn } from '@/lib/use-turn-on';

/**
 * Where installing works, and it isn't there already as far as anyone can tell. Chrome, Edge and Samsung's
 * browser say when they can with an event, so without that button it's there or they were asked lately.
 */
const OFFERED: Way[] = [
    'button',
    'iphone',
    'iphone-old',
    'iphone-chrome',
    'iphone-firefox',
    'android-firefox',
    'mac',
    'firefox',
];

/** Both are said there anyway, or would only be in the way. An artifact is an app of its own. */
function isQuiet(path: string): boolean {
    return /^\/welcome(\/|$)|^\/pages\/\d+\/app$/.test(path) || path === '/settings/general';
}

interface InstallFacts {
    way: Way;
    /** Without HTTPS the app gets no notifications, and those are the reason to have it. */
    isSecure: boolean;
    /** By any nano, since that shows what the app is good for. */
    wasAnswered: boolean;
    path: string;
    isSettled: boolean;
}

export function offersInstall({
    way,
    isSecure,
    wasAnswered,
    path,
    isSettled,
}: InstallFacts): boolean {
    return OFFERED.includes(way) && isSecure && wasAnswered && !isQuiet(path) && !isSettled;
}

interface PushFacts {
    isInstalled: boolean;
    support: Support;
    /** Browsers end what someone subscribed to with their permission, so on `default` there's nothing. */
    permission: NotificationPermission | undefined;
    path: string;
    isSettled: boolean;
}

export function offersPush(facts: PushFacts): boolean {
    return (
        facts.isInstalled &&
        facts.support === 'ready' &&
        facts.permission === 'default' &&
        !isQuiet(facts.path) &&
        !facts.isSettled
    );
}

const listeners = new Set<() => void>();

function subscribe(listener: () => void): () => void {
    listeners.add(listener);

    return () => listeners.delete(listener);
}

/** Whether this browser was asked already, and what to call once it was. It's never asked again. */
export function useSettled(name: string): [boolean, () => void] {
    const isSettled = useSyncExternalStore(
        subscribe,
        () => kept('localStorage', name) !== null,
        () => true,
    );

    return [
        isSettled,
        () => {
            keep('localStorage', name, 'settled');
            listeners.forEach((listener) => listener());
        },
    ];
}

function usePath(): string {
    return usePage().url.split('?')[0] ?? '';
}

/** Offer to install the app, once a nano has shown what it's good for. */
export function useInstallOffer() {
    const { wasAnswered } = usePage<SharedProps>().props;
    const way = useInstall();
    const path = usePath();
    const [isSettled, settle] = useSettled('install-offer');
    const isDue = offersInstall({
        way,
        isSecure: window.isSecureContext,
        wasAnswered: wasAnswered === true,
        path,
        isSettled,
    });

    return isDue ? { settle } : undefined;
}

/** Offer notifications in the installed app, as soon as the key is there that one tap needs. */
export function usePushOffer() {
    const path = usePath();
    const [key, setKey] = useState<string>();
    const [isSettled, settle] = useSettled('push-offer');
    const { turnOn, isBusy, error, setError } = useTurnOn();
    const support = usePushSupport();
    const permission = usePermission();
    const isDue = offersPush({
        isInstalled: isInstalled(),
        support,
        permission,
        path,
        isSettled,
    });
    const isMissing = isDue && !key;

    useEffect(() => {
        if (isMissing) {
            router.reload({
                only: ['pushKey'],
                onSuccess: ({ props }) => setKey((props as { pushKey?: string }).pushKey),
                // Another page asks again...
                onNetworkError: () => false,
            });
        }
    }, [isMissing, path]);

    // Their yes ends the permission's `default`, but it isn't done before the server knows...
    if (!key || !(isDue || isBusy || error)) {
        return undefined;
    }

    return {
        error,
        isBusy,
        /** Missing once they blocked it, because then a browser doesn't ask again. */
        turnOn: support === 'ready' ? () => turnOn(key) : undefined,
        turnDown: () => {
            setError(undefined);
            settle();
        },
    };
}
