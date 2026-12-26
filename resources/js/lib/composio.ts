import type { App } from '@/lib/connections';

/** What Composio is to this install, for whoever is looking. */
export interface Composio {
    /** Whether this person can connect apps with it. */
    on: boolean;
    /** Whether the others here may use it too. Only for whoever runs the server. */
    shared: boolean;
    /** How many connections go through it, of everyone. Only for whoever runs the server. */
    connections: number;
}

/** An app that Composio has a sign-in for. The words are Composio's. */
export interface ManagedApp {
    id: string;
    name: string;
    about: string;
    tools: number;
}

export type ManagedFound =
    { kind: 'apps'; apps: ManagedApp[] } | { kind: 'problem'; problem: string } | null;

/** What someone is about to connect through it. */
export type ManagedPick = Pick<ManagedApp, 'id' | 'name'>;

/** Composio in the list of apps, in the category of the others that reach many services. */
export const COMPOSIO: App = {
    id: 'composio',
    name: 'Composio',
    category: 'Many apps at once',
    about: 'Hundreds of apps, each with a click and a sign-in.',
    address: '',
    read_only: null,
    sign_in: 'oauth',
    token_page: null,
    registrar: null,
    also: ['more apps', 'tool router'],
};

/** What Composio calls the apps that someone would have to register here first. */
const KNOWN: Record<string, string> = {
    'google-calendar': 'googlecalendar',
    gmail: 'gmail',
    'google-drive': 'googledrive',
    slack: 'slack',
    hubspot: 'hubspot',
    asana: 'asana',
};

/** The same app at Composio, for one that would need a set-up here. */
export function managedOf(app?: { id: string; name: string }): ManagedPick | undefined {
    const id = app && KNOWN[app.id];

    return id ? { id, name: app.name } : undefined;
}

/** What to look for at Composio if a link leads there, such as the one in a chat. Empty for any app. */
export function askedOfComposio(apps: App[], url: string): string | null {
    const id = new URLSearchParams(url.split('?')[1]).get('composio');

    return id === null ? null : (apps.find((app) => app.id === id)?.name ?? '');
}
