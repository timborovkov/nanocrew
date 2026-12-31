import { useSyncExternalStore } from 'react';

/** Makes a hook that says whether a media query fits, also as that changes. */
export function mediaHook(query: string): () => boolean {
    const subscribe = (listener: () => void) => {
        const media = matchMedia(query);
        media.addEventListener('change', listener);

        return () => media.removeEventListener('change', listener);
    };

    return () =>
        useSyncExternalStore(
            subscribe,
            () => matchMedia(query).matches,
            () => false,
        );
}

/** Whether there's only room for one thing at a time: the chats, or what's opened from them. */
export const usePhone = mediaHook('(width < 48rem)');

/** Whether what's open beside a chat covers it, as `SidePanel` does. */
export function coversChat(): boolean {
    return matchMedia('(width < 64rem)').matches;
}

export function isStill(): boolean {
    return matchMedia('(prefers-reduced-motion: reduce)').matches;
}
