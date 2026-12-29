import type { PendingVisit, VisitOptions } from '@inertiajs/core';
import { router } from '@inertiajs/react';
import { useEffect, useState } from 'react';

/** Where someone is on their way to. */
export interface Visit {
    path: string;
    /** Whether it takes long enough to show what's coming. A quick one would only flicker. */
    slow: boolean;
}

const SLOW = 250;

/** How many layouts here do that. A page without one keeps its bar at the top. */
let layouts = 0;

/** Where the page itself shows what's coming, a bar on top would say it twice. */
export function visitOptions(
    href: string,
    { method = 'get', showProgress = true }: VisitOptions,
): VisitOptions {
    // This wins over what the visit asked for, and what loads in the background asks for no bar...
    return { showProgress: showProgress && (method !== 'get' || !showsWhatComes(href)) };
}

/** Whether the shape of a page shows while it's on its way. */
function showsWhatComes(href: string): boolean {
    if (layouts === 0) {
        return false;
    }

    const path = new URL(href, location.href).pathname;

    return path !== location.pathname && path !== '/';
}

/** Whether someone goes to a page, rather than one that's there getting something new. */
export function opensPage({ method, async, prefetch, only, except }: PendingVisit): boolean {
    return method === 'get' && !async && !prefetch && only.length === 0 && except.length === 0;
}

/** The page that's being opened, so the rest of the screen can already be there. */
export function useVisiting(): Visit | undefined {
    const [path, setPath] = useState<string>();
    const [slow, setSlow] = useState<string>();

    useEffect(() => {
        layouts += 1;
        let id: string | undefined;

        const stopStart = router.on('start', ({ detail }) => {
            const { id: started, url } = detail.visit;

            if (opensPage(detail.visit)) {
                id = started;
                // The same page with something else in it stays as it is...
                setPath(url.pathname === location.pathname ? undefined : url.pathname);
            }
        });
        const stopFinish = router.on('finish', ({ detail }) => {
            // One that was called off ends after the next has begun...
            if (detail.visit.id === id) {
                setPath(undefined);
                setSlow(undefined);
            }
        });

        return () => {
            layouts -= 1;
            stopStart();
            stopFinish();
        };
    }, []);

    useEffect(() => {
        if (!path) {
            return undefined;
        }

        const timer = setTimeout(() => setSlow(path), SLOW);

        return () => clearTimeout(timer);
    }, [path]);

    return path ? { path, slow: slow === path } : undefined;
}
