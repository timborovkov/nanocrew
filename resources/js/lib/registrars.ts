import type { App } from '@/lib/connections';

/** A company that only lets in registered apps. The list is in `src/services/registrars.rs`. */
export interface Registrar {
    id: string;
    name: string;
    /** What the app has to be allowed to ask people for. */
    scopes: string[];
    /** Whether there's an app this person can sign in with, so nobody has to register one. */
    ready: boolean;
}

/** An app someone registered, for whoever may change it. */
export interface RegisteredApp {
    id: number;
    registrar: string | null;
    name: string;
    client_id: string;
    /** Whether everyone on this server signs in with it. */
    shared: boolean;
    /** How many connections would stop without it, and how many people have them. */
    connections: number;
    people: number;
}

export function registrarOf(app: App | undefined, registrars: Registrar[]): Registrar | undefined {
    return registrars.find(({ id }) => id === app?.registrar);
}

/** What someone has to do before they can connect an app, if a click isn't enough. */
export function setUpOf(app: App, registrars: Registrar[]): string | null {
    const registrar = registrarOf(app, registrars);
    const isEasy = app.sign_in !== 'token' && (!registrar || registrar.ready);

    if (isEasy) {
        return null;
    }

    // Someone with a key needs no registered app...
    return app.token_page ? 'Needs a token' : 'One-time set-up';
}

/** Whether one app at the company is for more than one of its apps here. */
export function isForSeveral({ id }: Registrar): boolean {
    return id === 'google' || id === 'microsoft';
}

/** Why a company won't send people back to this server, if it's clear that it won't. */
export function redirectProblem({ id, name }: Registrar, address: string): string | null {
    const { protocol, hostname } = new URL(address);
    const isLocal = hostname === 'localhost' || hostname === '127.0.0.1' || hostname === '[::1]';

    if (id === 'microsoft' && protocol === 'http:' && isLocal && hostname !== 'localhost') {
        return 'Microsoft sends people back to localhost, but not to a number such as 127.0.0.1. Change APP_URL to http://localhost first.';
    }

    if (isLocal) {
        return null;
    }

    if (protocol !== 'https:') {
        return `${name} only sends people back to addresses that start with https. Give this server one first.`;
    }

    // Numbers with dots, or anything with colons...
    const isNumber = /^[\d.]+$/.test(hostname) || hostname.startsWith('[');

    return id === 'google' && isNumber
        ? 'Google only sends people back to a domain name, not to an IP address. Give this server one first.'
        : null;
}

/** The page where Slack makes an app that has everything filled in. One for a token sends nobody back. */
export function slackAppPage({ scopes }: Registrar, redirectAddress?: string): string {
    const manifest = {
        display_information: { name: 'Nanocrew' },
        oauth_config: {
            redirect_urls: redirectAddress && [redirectAddress],
            scopes: { user: scopes },
        },
        settings: { is_mcp_enabled: true },
    };

    return `https://api.slack.com/apps?new_app=1&manifest_json=${encodeURIComponent(JSON.stringify(manifest))}`;
}

/** What happens to connections when their app goes away. */
export function stopsText({ connections, people, shared }: RegisteredApp): string {
    if (connections === 0) {
        return 'No connection uses it.';
    }

    const which = connections === 1 ? '1 connection' : `${connections} connections`;
    const whose = shared ? ` of ${people === 1 ? '1 person' : `${people} people`}` : '';

    return `${which}${whose} ${connections === 1 ? 'stops' : 'stop'} working until someone signs in again.`;
}
