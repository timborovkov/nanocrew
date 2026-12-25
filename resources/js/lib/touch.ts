import { useSyncExternalStore } from 'react';

const QUERY = '(pointer: coarse)';

function subscribe(listener: () => void): () => void {
    const query = matchMedia(QUERY);
    query.addEventListener('change', listener);

    return () => query.removeEventListener('change', listener);
}

/** Whether someone mostly uses a finger here, which can't point at something without pressing it. */
export function useTouch(): boolean {
    return useSyncExternalStore(
        subscribe,
        () => matchMedia(QUERY).matches,
        () => false,
    );
}
