import { router } from '@inertiajs/react';

import { askFor } from '@/lib/artifact-messages';

/** Something a guest wrote to a nano, and what came of it. */
export interface GuestTurn {
    id: number;
    text: string;
    /** Whether the artifact put it together, and they only pressed Send. */
    from_artifact: boolean;
    answers: string[];
    progress: 'working' | 'waiting' | 'done' | 'failed' | 'stopped';
    /** Why it failed, only for whoever pays for it. */
    error?: string | null;
    at: string;
}

export type WhyNot = 'role' | 'off' | 'nobody' | 'used_up' | 'unavailable' | 'busy';

/** What a guest and the nano say to each other. */
export interface GuestChat {
    turns: GuestTurn[];
    /** What the nano is called. */
    nano: string;
    /** Who pays for it, and reads it too. */
    reader: string | null;
    /** How often they can still write for now. */
    left: number;
    why_not: WhyNot | null;
}

/** The server says the same when something is sent anyway. */
export const WHY_NOT: Record<WhyNot, string> = {
    role: 'You can only look at this.',
    off: 'Guests can’t write here.',
    nobody: 'Nobody here pays for your messages any more. Ask whoever sent you the link.',
    used_up: 'You wrote as often as you can for now. Try again in a few hours.',
    unavailable: 'You can’t write here right now. Ask whoever sent you the link.',
    busy: '',
};

/** What to say under a message that has no answer yet, or won't get one. */
export function stateOf({ progress, answers }: GuestTurn, nano: string, reader: string): string {
    switch (progress) {
        case 'working':
            return `${nano} is working on it`;
        case 'waiting':
            return `Waits until ${reader} allows it`;
        case 'failed':
            return 'That didn’t work. Try again later.';
        case 'stopped':
            return 'Stopped';
        case 'done':
            return answers.length > 0 ? '' : 'Done';
    }
}

/** Whether there's anything about writing to show at all. */
export function hasChat(chat: GuestChat | null | undefined): chat is GuestChat {
    return !!chat && (chat.why_not !== 'off' || chat.turns.length > 0);
}

/** Write to the nano. Returns why it didn't go, if it didn't. */
export function writeAsGuest(
    page: number,
    text: string,
    fromArtifact = false,
): Promise<string | undefined> {
    return askFor(`/guest/${page}/messages`, { text, from_artifact: fromArtifact }, ['guestChat']);
}

export function stopAsGuest(page: number): void {
    router.delete(`/guest/${page}/messages`, {
        async: true,
        preserveScroll: true,
        preserveState: true,
        preserveUrl: true,
        only: ['guestChat'],
    });
}
