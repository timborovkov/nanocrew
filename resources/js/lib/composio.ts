import type { App } from '@/lib/connections';
import { reveal } from '@/lib/reveal';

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
    categories: string[];
}

/** Everything there is to connect with it, the most used first. */
export type ManagedLibrary =
    { kind: 'apps'; apps: ManagedApp[] } | { kind: 'problem'; problem: string };

/** What someone is about to connect through it. */
export type ManagedPick = Pick<ManagedApp, 'id' | 'name'>;

/** What Composio calls the apps that someone would have to register here first. */
const KNOWN: Record<string, string> = {
    'google-calendar': 'googlecalendar',
    gmail: 'gmail',
    'google-drive': 'googledrive',
    outlook: 'outlook',
    'outlook-calendar': 'outlook',
    onedrive: 'one_drive',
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

/** A category in Composio's words, which come in small letters too. */
function categoryName(category: string): string {
    const name = reveal(category).trim();

    return name.charAt(0).toUpperCase() + name.slice(1);
}

/** The categories to browse, each with how many apps it has. */
export function categoriesOf(apps: ManagedApp[]): { name: string; count: number }[] {
    const counts = new Map<string, number>();

    for (const { categories } of apps) {
        for (const name of new Set(categories.map(categoryName))) {
            counts.set(name, (counts.get(name) ?? 0) + 1);
        }
    }

    return [...counts]
        .flatMap(([name, count]) => (name ? [{ name, count }] : []))
        .sort((one, other) => one.name.localeCompare(other.name));
}

/** The apps someone may mean. Those that are called that come before those that only mention it. */
export function lookIn(apps: ManagedApp[], search: string, category: string): ManagedApp[] {
    const words = search.toLowerCase().split(/\s+/).filter(Boolean);
    const named: ManagedApp[] = [];
    const others: ManagedApp[] = [];

    for (const app of apps) {
        const categories = app.categories.map(categoryName);

        if (category && !categories.includes(category)) {
            continue;
        }

        // Composio's names can be in one word, such as `googledrive`...
        const name = `${app.name} ${app.id}`.toLowerCase();
        const text = [name, app.about, ...categories].join(' ').toLowerCase();

        if (words.every((word) => name.includes(word))) {
            named.push(app);
        } else if (words.every((word) => text.includes(word))) {
            others.push(app);
        }
    }

    return [...named, ...others];
}
