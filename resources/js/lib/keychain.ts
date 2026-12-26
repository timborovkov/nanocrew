import { reveal } from '@/lib/reveal';
import type { Pickable } from '@/lib/types';

/** A login someone saved for their nanos. Its password and its key for codes never come back here. */
export interface SavedLogin {
    id: number;
    /** Such as `https://example.com`. */
    site: string;
    /** Empty where a site only wants a password. */
    username: string;
    has_code_key: boolean;
    all_nanos: boolean;
    nano_ids: number[];
    asks: boolean;
}

/** A site the way people say it. Plain http stays, because what's typed there can be read on the way. */
export function siteName(site: string): string {
    return site.replace(/^https:\/\//, '');
}

/** A login on a card. The username can be anything, so nothing in it stays hidden. */
export function loginName({ site, username }: { site: string; username: string }): string {
    return username ? `${siteName(site)}, as ${reveal(username)}` : siteName(site);
}

/** Where a login would be typed. The server has the last word, in `read_site` in `src/actions/keychain.rs`. */
export function siteOf(typed: string): string | undefined {
    const text = typed.trim();
    const address = text.includes('://') ? text : `https://${text}`;

    if (!URL.canParse(address)) {
        return undefined;
    }

    const { protocol, origin } = new URL(address);

    return /^https?:$/.test(protocol) ? origin : undefined;
}

/** Which nanos may use a login or a workplace, and whether they ask first. */
export function whoMayUse(
    login: Pick<SavedLogin, 'all_nanos' | 'nano_ids' | 'asks'>,
    nanos: Pickable[],
): string {
    const chosen = new Set(login.nano_ids);
    const names = nanos.filter(({ id }) => chosen.has(id)).map(({ name }) => name);
    const asks = login.asks ? 'you say yes each time' : 'without asking';

    if (login.all_nanos) {
        return `For all your nanos, ${asks}`;
    }

    return names.length > 0 ? `For ${names.join(', ')}, ${asks}` : 'No nano may use it yet';
}
