import { release } from '@/lib/files';
import type { Picked } from '@/lib/files';

/** The message someone is writing to one nano. */
export interface MessageDraft {
    text: string;
    picks: Picked[];
    /** What's on its way to the server. It comes back here if it doesn't get there. */
    sending?: { text: string; picks: Picked[] };
    /** How many times files were added that aren't ready yet. */
    preparing: number;
    problem?: string;
}

const EMPTY: MessageDraft = { text: '', picks: [], preparing: 0 };

// Kept outside the chat, so a draft survives a look at another nano...
const drafts = new Map<number, MessageDraft>();
const listeners = new Set<() => void>();

export function subscribe(listener: () => void): () => void {
    listeners.add(listener);

    return () => listeners.delete(listener);
}

export function readDraft(nanoId: number): MessageDraft {
    return drafts.get(nanoId) ?? EMPTY;
}

export function changeDraft(
    nanoId: number,
    change: (draft: MessageDraft) => Partial<MessageDraft>,
): void {
    const draft = readDraft(nanoId);

    drafts.set(nanoId, { ...draft, ...change(draft) });
    listeners.forEach((listener) => listener());
}

/** Move the draft out of the way of the next one while it's being sent. */
export function startSending(nanoId: number): { text: string; picks: Picked[] } {
    const { text, picks } = readDraft(nanoId);
    const sending = { text, picks };

    changeDraft(nanoId, () => ({ sending, text: '', picks: [], problem: undefined }));

    return sending;
}

export function finishSending(nanoId: number): void {
    readDraft(nanoId).sending?.picks.forEach(release);
    changeDraft(nanoId, () => ({ sending: undefined }));
}

/** Put a message that didn't arrive back, before anything written since. */
export function returnSending(nanoId: number, problem: string): void {
    changeDraft(nanoId, ({ sending, text, picks }) => ({
        sending: undefined,
        text: [sending?.text, text].filter(Boolean).join('\n'),
        picks: [...(sending?.picks ?? []), ...picks],
        problem,
    }));
}

/** Let go of picked files. The text stays, and so does a message that's being sent. */
export function leaveDraft(nanoId: number): void {
    readDraft(nanoId).picks.forEach(release);
    changeDraft(nanoId, () => ({ picks: [], problem: undefined }));
}
