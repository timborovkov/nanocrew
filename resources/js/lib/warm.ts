import { useEffect } from 'react';

import { whenIdle, whenQuiet } from '@/lib/typing';

/** The code of the places people go to most, the likeliest first. */
const PLACES = [
    () => import('@/pages/Nanos/Show'),
    () => import('@/pages/Groups/Show'),
    () => import('@/pages/Tasks/Index'),
    () => import('@/pages/Approvals/Index'),
    () => import('@/pages/Settings/General'),
];

/** Nobody waits for it, so the page that's there gets to finish first. */
const PAUSE = 500;

/**
 * Loads the code of the next pages while nothing else is going on, or the first visit to each would ask for
 * it only once the server has answered. It's only code: what's on a page always comes as someone goes there.
 */
export function useWarmPlaces(): void {
    useEffect(() => {
        if (savesData()) {
            return undefined;
        }

        let cancel: () => void = () => undefined;

        const warm = (next: number) => {
            const place = PLACES[next];

            if (place) {
                cancel = whenQuiet(() => {
                    cancel = whenIdle(() => {
                        let isOver = false;

                        cancel = () => {
                            isOver = true;
                        };
                        // Without it, the page asks again as it opens...
                        place().then(
                            () => isOver || warm(next + 1),
                            () => undefined,
                        );
                    });
                }, PAUSE);
            }
        };

        warm(0);

        return () => cancel();
    }, []);
}

function savesData(): boolean {
    const { connection } = navigator as { connection?: { saveData?: boolean } };

    return connection?.saveData === true;
}
