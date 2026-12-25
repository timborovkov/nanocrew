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
