import { useSyncExternalStore } from 'react';
import type { KeyboardEvent } from 'react';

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

/**
 * Whether a key sends a message. Shift starts a new line, and an input method uses Enter to pick a word.
 * The keyboard of a phone has no Shift+Enter, so there Enter is for new lines and a button sends.
 */
export function isSend(
    {
        key,
        shiftKey,
        ctrlKey,
        metaKey,
        nativeEvent,
    }: Pick<KeyboardEvent, 'key' | 'shiftKey' | 'ctrlKey' | 'metaKey'> & {
        nativeEvent: Pick<globalThis.KeyboardEvent, 'isComposing'>;
    },
    isTouch: boolean,
): boolean {
    return (
        key === 'Enter' && !shiftKey && !nativeEvent.isComposing && (!isTouch || ctrlKey || metaKey)
    );
}
