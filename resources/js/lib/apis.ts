import type { ServerSignIn } from '@/lib/types';

/** What an API's description comes to, before anything is saved. */
export interface ApiPreview {
    title: string;
    /** Where the API is, if the description says so. */
    address: string | null;
    /** The host it says the API is on, if that isn't where the description is from. */
    elsewhere: string | null;
    sign_in: ServerSignIn;
    header_name: string | null;
    advice: string | null;
    reads: number;
    changes: number;
    unusable: number;
    left_out: number;
}

/** Where a description comes from: an address, or text that was pasted. */
export type Source = { place: string } | { text: string };

/** The page for a new API. It's for the same nano as the page someone comes from. */
export function newApi(url: string): string {
    const nano = new URLSearchParams(url.split('?')[1]).get('nano');
    const page = '/settings/connections/apis/new';

    return nano ? `${page}?${new URLSearchParams({ nano })}` : page;
}

/** What nanos get from an API, and what they don't. */
export function whatItOffers({ reads, changes, unusable, left_out }: ApiPreview): string[] {
    const only = (count: number, text: string) => (count > 0 ? [text] : []);

    return [
        ...only(reads, `${reads} ${reads === 1 ? 'tool reads' : 'tools read'} something`),
        ...only(changes, `${changes} ${changes === 1 ? 'tool changes' : 'tools change'} something`),
        ...only(unusable, `${unusable} can’t be used, and the next page says why`),
        ...only(left_out, `${left_out} more don’t fit, because an API can have 200 tools here`),
    ];
}
