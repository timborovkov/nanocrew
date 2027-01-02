/** The places at the bottom of a phone. */
export type Tab = 'chats' | 'tasks' | 'approvals' | 'you';

/** Which of them a page belongs to. The others cover the whole screen. */
export function tabOf(path: string): Tab | undefined {
    if (path === '/') {
        return 'chats';
    }

    if (/^\/spaces\/\d+\/tasks$/.test(path)) {
        return 'tasks';
    }

    if (path === '/approvals') {
        return 'approvals';
    }

    return /^\/settings(\/|$)/.test(path) ? 'you' : undefined;
}

/** Whether a page is opened from the list of chats, and lies on top of it on a phone. */
export function isOverList(path: string): boolean {
    return /^\/((nanos|groups)\/(\d+|new)|chats\/\d+|import|search)$/.test(path);
}

/** Whether a finger can pull it away again. Only a chat: what someone filled in elsewhere would be gone. */
export function canBePulled(path: string): boolean {
    return /^\/(nanos|groups|chats)\/\d+$/.test(path);
}

/** Where a page is in what the browser went through. */
export interface Entry {
    path: string;
    index: number | undefined;
}

/**
 * Which entry was opened right from the list, so that going back leads there. Any that someone goes
 * back to stays what it was.
 */
export function openedFromList(
    known: number | undefined,
    before: Entry,
    now: Entry,
): number | undefined {
    if (now.index === undefined || before.index === undefined || now.index !== before.index + 1) {
        return known;
    }

    if (before.path === '/') {
        return now.index;
    }

    return known === now.index ? undefined : known;
}

/** Whether a page that was pulled this far, and this fast in the end, goes on by itself. */
export function goesAway(pulled: number, width: number, speed: number): boolean {
    return speed > 0.45 || (pulled > width * 0.45 && speed > -0.2);
}

/** Where the actions of a row come to rest: all in sight, or gone. */
export function staysOpen(pulled: number, width: number, speed: number): boolean {
    return speed > 0.4 || (pulled > width * 0.4 && speed > -0.2);
}

/** Whether a sheet that was pulled down goes away. */
export function closesSheet(pulled: number, speed: number): boolean {
    return (pulled > 24 && speed > 0.4) || (pulled > 90 && speed > -0.2);
}
