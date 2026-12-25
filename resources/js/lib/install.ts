import { useSyncExternalStore } from 'react';

/** What Chrome and Edge hand over, to ask someone whether they want to install the app. */
interface Offer extends Event {
    prompt: () => Promise<unknown>;
}

/** How this browser installs the app: with a button, by hand, or not at all. */
export type Way = 'installed' | 'button' | 'iphone' | 'mac' | 'insecure' | 'menu';

let offer: Offer | undefined;
const listeners = new Set<() => void>();

/** Keep the browser's offer for the button in Settings. Called once, because it comes early. */
export function watchInstall(): void {
    window.addEventListener('beforeinstallprompt', (event) => {
        // Otherwise Android shows a banner of its own...
        event.preventDefault();
        change(event as Offer);
    });
    window.addEventListener('appinstalled', () => change(undefined));
}

function change(next: Offer | undefined): void {
    offer = next;
    listeners.forEach((listener) => listener());
}

/** Ask. An offer works once, and the browser makes another if they said no. */
export function install(): void {
    const asked = offer;

    change(undefined);
    void asked?.prompt();
}

/** An iPad says it's a Mac, but no Mac has a touch screen. */
export function isIPhone(agent: string, touches: number): boolean {
    return /iPhone|iPad|iPod/.test(agent) || (agent.includes('Macintosh') && touches > 1);
}

export function isInstalled(): boolean {
    return (
        matchMedia('(display-mode: standalone)').matches ||
        // How an iPhone has always said it...
        (navigator as { standalone?: boolean }).standalone === true
    );
}

export function wayFor(agent: string, touches: number, isSecure: boolean): Way {
    if (isIPhone(agent, touches)) {
        return 'iphone';
    }

    if (!isSecure) {
        return 'insecure';
    }

    return agent.includes('Macintosh') && !/Chrome|Firefox/.test(agent) ? 'mac' : 'menu';
}

function read(): Way {
    if (isInstalled()) {
        return 'installed';
    }

    return offer
        ? 'button'
        : wayFor(navigator.userAgent, navigator.maxTouchPoints, window.isSecureContext);
}

function subscribe(listener: () => void): () => void {
    listeners.add(listener);

    return () => listeners.delete(listener);
}

export function useInstall(): Way {
    return useSyncExternalStore(subscribe, read, () => 'menu');
}
