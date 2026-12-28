import { isInstalled, isIPhone } from '@/lib/install';

/** What this browser can do about notifications. */
export type Support = 'ready' | 'denied' | 'insecure' | 'install' | 'missing';

export function pushSupport(): Support {
    if (!window.isSecureContext) {
        return 'insecure';
    }

    if (!('serviceWorker' in navigator && 'PushManager' in window && 'Notification' in window)) {
        // An iPhone only has them in an app on the Home Screen...
        return isIPhone(navigator.userAgent, navigator.maxTouchPoints) && !isInstalled()
            ? 'install'
            : 'missing';
    }

    return permission() === 'denied' ? 'denied' : 'ready';
}

/** What someone answered this browser about notifications, once it was asked. */
let answer: NotificationPermission | undefined;
const listeners = new Set<() => void>();

/**
 * What someone answered about notifications, if this browser has any. Browsers ask another process each time
 * and hold up the whole page until it says so, so this only does it when the answer may have changed.
 */
export function permission(): NotificationPermission | undefined {
    if ('Notification' in window) {
        answer ??= Notification.permission;
    }

    return answer;
}

/** People change it in the browser's own settings, and then come back to the page. */
export function watchPermission(listener: () => void): () => void {
    if (listeners.size === 0) {
        window.addEventListener('focus', askAgain);
        document.addEventListener('visibilitychange', askAgain);
    }

    listeners.add(listener);

    return () => {
        listeners.delete(listener);

        if (listeners.size === 0) {
            window.removeEventListener('focus', askAgain);
            document.removeEventListener('visibilitychange', askAgain);
            answer = undefined;
        }
    };
}

function askAgain(): void {
    const before = answer;
    answer = undefined;

    if (permission() !== before) {
        listeners.forEach((listener) => listener());
    }
}

/** What the server needs to reach this browser. */
type Browser = {
    endpoint: string;
    key: string;
    auth: string;
    device: string;
};

/**
 * Ask for permission and subscribe. Call it from a click, because browsers ignore it otherwise.
 * Nothing comes back if they said no.
 */
export async function subscribe(serverKey: string): Promise<Browser | undefined> {
    const given = await Notification.requestPermission();
    askAgain();

    if (given !== 'granted') {
        return undefined;
    }

    await navigator.serviceWorker.register('/sw.js');

    const { pushManager } = await navigator.serviceWorker.ready;

    // One made for another key would never get anything...
    await (await pushManager.getSubscription())?.unsubscribe();

    const { endpoint, keys } = (
        await pushManager.subscribe({
            userVisibleOnly: true,
            applicationServerKey: keyBytes(serverKey),
        })
    ).toJSON();

    if (!endpoint || !keys?.p256dh || !keys.auth) {
        throw new Error('The browser gave no complete subscription.');
    }

    return { endpoint, key: keys.p256dh, auth: keys.auth, device: deviceName(navigator.userAgent) };
}

export async function unsubscribe(): Promise<void> {
    const registration = await navigator.serviceWorker?.getRegistration('/sw.js');

    await (await registration?.pushManager.getSubscription())?.unsubscribe();
}

export function keyBytes(key: string): Uint8Array<ArrayBuffer> {
    const text = atob(key.replaceAll('-', '+').replaceAll('_', '/'));

    return Uint8Array.from(text, (char) => char.charCodeAt(0));
}

const BROWSERS: [RegExp, string][] = [
    [/Edg\w*\//, 'Edge'],
    [/OPR\//, 'Opera'],
    [/Firefox\/|FxiOS\//, 'Firefox'],
    [/Chrome\/|CriOS\//, 'Chrome'],
    [/Safari\//, 'Safari'],
];

const SYSTEMS: [RegExp, string][] = [
    [/iPhone/, 'iPhone'],
    [/iPad/, 'iPad'],
    [/Android/, 'Android'],
    [/Windows/, 'Windows'],
    [/Mac OS X/, 'Mac'],
    [/CrOS/, 'ChromeOS'],
    [/Linux/, 'Linux'],
];

/** A name to tell someone's browsers apart by. */
export function deviceName(userAgent: string): string {
    const named = (list: [RegExp, string][]) =>
        list.find(([pattern]) => pattern.test(userAgent))?.[1];

    return `${named(BROWSERS) ?? 'Browser'} on ${named(SYSTEMS) ?? 'an unknown device'}`;
}
