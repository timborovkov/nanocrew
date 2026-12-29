import type { KeyboardEvent } from 'react';

import { mediaHook } from '@/lib/media';

/** Whether someone mostly uses a finger here, which can't point at something without pressing it. */
export const useTouch = mediaHook('(pointer: coarse)');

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
