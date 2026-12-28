import { setUpOf } from '@/lib/registrars';
import type { Registrar } from '@/lib/registrars';
import { reveal } from '@/lib/reveal';
import type { Pickable, Server, ServerSignIn } from '@/lib/types';

/** A well-known service to pick from. The list is in `src/services/apps.rs`. */
export interface App {
    id: string;
    name: string;
    category: string;
    about: string;
    address: string;
    /** The address where it only offers tools that read. */
    read_only: string | null;
    sign_in: ServerSignIn;
    /** Where to get a token. One that people sign in to can have this too, as another way in. */
    token_page: string | null;
    /** What to know about that token before making one. */
    key_about: string | null;
    /** Where a token goes, if the server at `address` doesn't take one. */
    key_api: { address: string } | null;
    /** The company to register an app with first, if it doesn't take new ones by itself. */
    registrar: string | null;
    also: string[];
}

/** One from the public list, in the words of whoever added it. */
export interface Listed {
    id: string;
    name: string;
    about: string;
    address: string;
    sign_in: ServerSignIn;
    header_name: string | null;
}

export type Found =
    { kind: 'servers'; servers: Listed[] } | { kind: 'problem'; problem: string } | null;

/** What the form starts with. */
export interface Preset {
    /** The app it's for. Someone who adds a server of their own fills in everything. */
    app?: App;
    /** Whether it's from the public list, so nobody here has looked at it. */
    unchecked?: boolean;
    name: string;
    address: string;
    signIn: ServerSignIn;
    headerName: string;
}

/** What it means that git and gh use the token too. */
export const GIT_HINT =
    'The nanos below can then clone, push and open pull requests for you, without signing in one by one. ' +
    'Commands go by your approval mode, not by the rules for this app’s tools. Whatever runs on a nano’s ' +
    'computer meanwhile could read the token, also what others in a shared space left there.';

export const CUSTOM: Preset = { name: '', address: '', signIn: 'none', headerName: '' };

export function presetOf(app: App): Preset {
    return { ...CUSTOM, app, name: app.name, address: app.address, signIn: app.sign_in };
}

export function presetOfListed({ name, address, sign_in, header_name }: Listed): Preset {
    return {
        unchecked: true,
        // As long as a connection's name can be...
        name: reveal(name).slice(0, 60),
        address,
        signIn: sign_in,
        headerName: header_name ?? '',
    };
}

/** The form a link asks for, such as the one in a chat. */
export function askedFor(apps: App[], url: string): Preset | null {
    const id = new URLSearchParams(url.split('?')[1]).get('add');
    const app = apps.find((app) => app.id === id);

    return app ? presetOf(app) : null;
}

/**
 * The apps someone may mean, by category, in the order of the list. In each, the ones that only take
 * a click come first.
 */
export function appsFor(
    apps: App[],
    search: string,
    registrars: Registrar[],
): [category: string, apps: App[]][] {
    const words = search.toLowerCase().split(/\s+/).filter(Boolean);
    const groups = new Map<string, App[]>();

    for (const app of apps) {
        const text = [app.name, app.category, app.about, ...app.also].join(' ').toLowerCase();

        if (words.every((word) => text.includes(word))) {
            groups.set(app.category, [...(groups.get(app.category) ?? []), app]);
        }
    }

    const isEasy = (app: App) => setUpOf(app, registrars) === null;

    return [...groups].map(([category, group]) => [
        category,
        [...group.filter(isEasy), ...group.filter((app) => !isEasy(app))],
    ]);
}

export function isConnected(app: App, servers: Pick<Server, 'address'>[]): boolean {
    return servers.some((server) => appOf(server, [app]));
}

/** What a new connection is called at first. Nothing if there's one like that, so people tell them apart. */
export function firstName(name: string, servers: Pick<Server, 'name'>[]): string {
    const read = (text: string) => reveal(text).trim().toLowerCase();

    return servers.some((server) => read(server.name) === read(name)) ? '' : name;
}

/** Says what the name of one more account is for. */
export function nameHint(app: string): string {
    return `It tells your accounts apart, for you and your nanos. For example, ${app} for work.`;
}

/** The app from our list that a server is, going by its address and never by its name. */
export function appOf({ address }: Pick<Server, 'address'>, apps: App[]): App | undefined {
    return apps.find(({ address: usual, read_only, key_api }) =>
        [usual, read_only, key_api?.address].includes(address),
    );
}

/** Where a new connection to an app will go. */
export function placeOf(app: App, signIn: ServerSignIn, onlyRead: boolean): string {
    if (signIn === 'token' && app.key_api) {
        return app.key_api.address;
    }

    return onlyRead && app.read_only ? app.read_only : app.address;
}

const SIGN_INS: Record<ServerSignIn, string> = {
    none: 'No sign-in',
    token: 'Token',
    header: 'Header',
    oauth: 'Sign in with your account',
};

export const SIGN_IN_OPTIONS = (Object.keys(SIGN_INS) as ServerSignIn[]).map((value) => ({
    value,
    label: SIGN_INS[value],
}));

/** Who may use a server. */
export type Access = Pick<Server, 'all_nanos' | 'nano_ids'>;

/** The nanos a new connection starts out for: what someone picked before a sign-in failed, or else all of them. */
export function firstChoice(crew: { id: number }[], picked: unknown): Access {
    if (!Array.isArray(picked)) {
        return { all_nanos: true, nano_ids: [] };
    }

    const wanted = new Set<unknown>(picked);

    return { all_nanos: false, nano_ids: crew.flatMap(({ id }) => (wanted.has(id) ? [id] : [])) };
}

/** Who is picked, while the list of nanos is folded. */
export function pickedNanos({ all_nanos, nano_ids }: Access, crew: Pickable[]): string {
    if (all_nanos) {
        return 'Pick only some';
    }

    const chosen = new Set(nano_ids);
    const names = crew.filter(({ id }) => chosen.has(id)).map(({ name }) => name);

    return names.length > 0
        ? `${names.length} of ${crew.length}: ${names.join(', ')}`
        : 'Nobody picked yet';
}

export function toolCount(count: number): string {
    return count === 1 ? '1 tool' : `${count} tools`;
}
