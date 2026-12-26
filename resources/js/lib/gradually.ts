import { useDeferredValue } from 'react';

/** About two screens of them. */
const FIRST = 30;

/**
 * The lines of a chat, only the latest at first. The rest follows right after, out of sight, so a long
 * chat opens as fast as a short one. That can stop for a key someone presses meanwhile.
 */
export function useGradually<Line>(lines: Line[]): Line[] {
    const hasAll = useDeferredValue(true, false);

    return hasAll ? lines : lines.slice(-FIRST);
}
