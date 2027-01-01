import { useEffect } from 'react';

import { whenIdle, whenQuiet } from '@/lib/typing';

type Load = () => Promise<unknown>;

/** The code of the places people go to most, the likeliest first. */
const PLACES: Load[] = [
    () => import('@/pages/Nanos/Show'),
    () => import('@/pages/Groups/Show'),
    () => import('@/pages/Tasks/Index'),
    () => import('@/pages/Approvals/Index'),
    () => import('@/pages/Settings/General'),
];

/** Nobody waits for it, so the page that's there gets to finish first. */
const PAUSE = 500;

/** Loads the code of the next pages, or the first visit to each would ask for it only after the server's answer. */
export function useWarmPlaces(): void {
    useWarm(PLACES);
}

/**
 * Loads code that someone may soon need, one after the other, while nothing else is going on. It's only code:
 * what's on a page always comes as someone goes there. The list has to be the same each time.
 */
export function useWarm(loads: Load[]): void {
    useEffect(() => {
        if (savesData()) {
            return undefined;
        }

        let cancel: () => void = () => undefined;

        const warm = (next: number) => {
            const load = loads[next];

            if (load) {
                cancel = whenQuiet(() => {
                    cancel = whenIdle(() => {
                        let isOver = false;

                        cancel = () => {
                            isOver = true;
                        };
                        // Without it, the page asks again as it opens...
                        load().then(
                            () => isOver || warm(next + 1),
                            () => undefined,
                        );
                    });
                }, PAUSE);
            }
        };

        warm(0);

        return () => cancel();
    }, [loads]);
}

function savesData(): boolean {
    const { connection } = navigator as { connection?: { saveData?: boolean } };

    return connection?.saveData === true;
}
