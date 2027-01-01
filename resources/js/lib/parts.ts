import type { HttpRequestConfig, HttpResponse } from '@inertiajs/core';
import { http } from '@inertiajs/core';

const HEADER = 'X-Parts';

/**
 * How many parts a request names. At eight letters each that's 5.6 KB, and some proxies refuse a header of more
 * than 8 KB.
 */
const MOST = 700;
/** More are kept, because another answer may come before the one to a request that named them. */
const KEPT = 2 * MOST;

/** The names of the parts of something, in the places they're at. */
type Names = string | null | Names[] | { [field: string]: Names };

interface Answer {
    props: Record<string, unknown>;
    parts?: Record<string, Names>;
}

interface Part {
    prop: string;
    value: unknown;
}

/**
 * Read only what changed of a page that loads some of itself again. Most of a long chat is the same each time.
 * The page says which parts it has, and the server leaves those out (`leave_out_known_parts`).
 */
export function readOnlyNewParts(): void {
    const { name, restore } = createParts();

    http.onRequest(name);
    http.onResponse(restore);
}

export function createParts() {
    /** The ones that came last are at the end. */
    const known = new Map<string, Part>();

    /** Say which parts of the props it asks for are here. */
    const name = (config: HttpRequestConfig): HttpRequestConfig => {
        const only = config.headers?.['X-Inertia-Partial-Data'];

        if (config.method !== 'get' || typeof only !== 'string') {
            return config;
        }

        const props = new Set(only.split(','));
        const names = [...known].filter(([, { prop }]) => props.has(prop)).map(([part]) => part);

        // Some proxies drop an empty one...
        return {
            ...config,
            headers: { ...config.headers, [HEADER]: names.slice(-MOST).join('') || 'none' },
        };
    };

    /** Put those back into the answer, before anything else reads it. */
    const restore = (response: HttpResponse): HttpResponse => {
        if (!response.headers[HEADER.toLowerCase()]) {
            return response;
        }

        const page = JSON.parse(response.data) as Answer;

        for (const [prop, names] of Object.entries(page?.parts ?? {})) {
            page.props[prop] = put(prop, names, page.props[prop]);
        }

        delete page.parts;
        [...known.keys()].slice(0, -KEPT).forEach((part) => known.delete(part));

        // Inertia takes a page that's read already as it is...
        return { ...response, data: page as never };
    };

    const put = (prop: string, names: Names, value: unknown): unknown => {
        if (typeof names === 'string') {
            const part = value === null ? known.get(names) : { prop, value };

            if (!part) {
                throw new Error('The server left out a part that this page doesn’t have.');
            }

            known.delete(names);
            known.set(names, { prop, value: part.value });

            return part.value;
        }

        if (Array.isArray(names)) {
            const items = value as unknown[];

            return names.map((item, index) =>
                item ? put(prop, item, items[index]) : items[index],
            );
        }

        const fields = { ...(value as Record<string, unknown>) };

        for (const [field, inside] of Object.entries(names ?? {})) {
            fields[field] = put(prop, inside, fields[field]);
        }

        return fields;
    };

    return { name, restore };
}
