import { useSyncExternalStore } from 'react';

/** What Chrome and Edge hand over, to ask someone whether they want to install the app. */
interface Offer extends Event {
    prompt: () => Promise<unknown>;
}

export const SERVER_GUIDE = 'https://github.com/timborovkov/nanocrew/blob/main/docs/server.md';

/** How this browser installs the app: with a button, by hand and then where, or not at all. */
export type Way =
    | 'installed'
    /** Just now, while this page was open. */
    | 'added'
    | 'button'
    | 'iphone'
    /** Before Safari 26, where Share is in sight and every such app opens in its own window. */
    | 'iphone-old'
    | 'iphone-chrome'
    | 'iphone-firefox'
    /** A browser on an iPhone that nobody checked, so it takes Safari. */
    | 'iphone-elsewhere'
    /** A page that another app shows by itself, which can't install anything. */
    | 'iphone-in-app'
    | 'android'
    | 'android-edge'
    | 'android-firefox'
    | 'android-samsung'
    | 'android-in-app'
    | 'mac'
    | 'chrome'
    | 'edge'
    | 'firefox'
    | 'none'
    | 'insecure';

/** An artifact that's an app of its own. */
export interface OwnApp {
    name: string;
    /** Where it is, without the site. */
    path: string;
    isGuest: boolean;
}

/** What it's good for. */
export const INSTALLED = 'It gets an icon and opens in a window of its own.';

let offer: Offer | undefined;
let wasAdded = false;
const listeners = new Set<() => void>();

/** Keep the browser's offer for the button in Settings. Called once, because it comes early. */
export function watchInstall(): void {
    window.addEventListener('beforeinstallprompt', (event) => {
        // Otherwise Android shows a banner of its own...
        event.preventDefault();
        change(event as Offer);
    });
    window.addEventListener('appinstalled', () => {
        wasAdded = true;
        change(undefined);
    });
}

/** What a browser offered was for the app that the page said it was until now. It makes another for the new one. */
export function forgetOffer(): void {
    wasAdded = false;
    change(undefined);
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
        // On a computer, without the system's bar on top...
        matchMedia('(display-mode: window-controls-overlay)').matches ||
        // How an iPhone has always said it...
        (navigator as { standalone?: boolean }).standalone === true
    );
}

export function isPhone(agent: string, touches: number): boolean {
    return agent.includes('Android') || isIPhone(agent, touches);
}

/** What the button says that puts an artifact among someone's apps. */
export function addLabel(): string {
    return isPhone(navigator.userAgent, navigator.maxTouchPoints)
        ? 'Add to Home Screen'
        : 'Install as an app';
}

/** Apps that show pages by themselves, and say so. */
const APPS =
    /FBAN|FBAV|FB_IAB|Instagram|LinkedInApp|Slack|Twitter|Snapchat|Pinterest|WhatsApp|Line\/|MicroMessenger|BytedanceWebview|musical_ly|GSA\//;

export function wayFor(agent: string, touches: number, isSecure: boolean): Way {
    if (isIPhone(agent, touches)) {
        return wayOnIPhone(agent);
    }

    if (!isSecure) {
        return 'insecure';
    }

    return agent.includes('Android') ? wayOnAndroid(agent) : wayOnComputer(agent);
}

function wayOnIPhone(agent: string): Way {
    // Only browsers end with Safari's name...
    if (APPS.test(agent) || !agent.includes('Safari/')) {
        return 'iphone-in-app';
    }

    if (agent.includes('CriOS/')) {
        return 'iphone-chrome';
    }

    if (agent.includes('FxiOS/')) {
        return 'iphone-firefox';
    }

    if (/EdgiOS|OPiOS|OPT\/|OPR\/|DuckDuckGo|Ddg\/|YaBrowser|Focus\//.test(agent)) {
        return 'iphone-elsewhere';
    }

    // Since Safari 26 the system's own version stays at 18, and only this one goes on. The steps for the
    // newest also fit when it isn't there...
    return versionOf('Version', agent) < 26 ? 'iphone-old' : 'iphone';
}

function wayOnAndroid(agent: string): Way {
    if (APPS.test(agent) || agent.includes('; wv)')) {
        return 'android-in-app';
    }

    if (agent.includes('SamsungBrowser/')) {
        return 'android-samsung';
    }

    if (agent.includes('EdgA/')) {
        return 'android-edge';
    }

    return agent.includes('Firefox/') ? 'android-firefox' : 'android';
}

function wayOnComputer(agent: string): Way {
    if (agent.includes('Firefox/')) {
        return agent.includes('Windows') && versionOf('Firefox', agent) >= 143 ? 'firefox' : 'none';
    }

    if (agent.includes('Edg/')) {
        return 'edge';
    }

    if (agent.includes('Chrome/')) {
        return 'chrome';
    }

    return agent.includes('Macintosh') && versionOf('Version', agent) >= 17 ? 'mac' : 'none';
}

/** The number after a name, or one that's newer than all if it doesn't say. */
function versionOf(name: string, agent: string): number {
    return Number(agent.match(new RegExp(`${name}/(\\d+)`))?.[1] ?? Infinity);
}

/** Whether an address only leads to the computer it's opened on. */
export function isOnlyHere(host: string): boolean {
    return /^(localhost|.+\.localhost|127(\.\d+){3}|0\.0\.0\.0|\[::1?\])$/.test(host);
}

/** Passkeys belong to a name, so an address of only numbers has none, and neither has plain http. */
export function mayHavePasskeys(host: string, isSecure: boolean): boolean {
    return isSecure && !/^\[|^\d+(\.\d+){3}$/.test(host);
}

function read(): Way {
    if (isInstalled()) {
        return 'installed';
    }

    if (offer) {
        return 'button';
    }

    return wasAdded
        ? 'added'
        : wayFor(navigator.userAgent, navigator.maxTouchPoints, window.isSecureContext);
}

function subscribe(listener: () => void): () => void {
    listeners.add(listener);

    return () => listeners.delete(listener);
}

export function useInstall(): Way {
    return useSyncExternalStore(subscribe, read, () => 'none');
}
