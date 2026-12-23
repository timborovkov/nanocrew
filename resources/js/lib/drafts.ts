import { release } from '@/lib/files';
import type { Picked } from '@/lib/files';
import type { Answered } from '@/lib/replies';

interface Written {
    text: string;
    picks: Picked[];
    /** The message it answers. */
    answers?: Answered;
}

/** The message someone is writing to one nano. */
export interface MessageDraft extends Written {
    /** What's on its way to the server. It comes back here if it doesn't get there. */
    sending?: Written;
    /** How many times files were added that aren't ready yet. */
    preparing: number;
    problem?: string;
}

const EMPTY: MessageDraft = { text: '', picks: [], preparing: 0 };

const PREFIX = 'draft-';

// Kept outside the chat, so a draft survives a look at another nano...
const drafts = new Map<number, MessageDraft>();
const listeners = new Set<() => void>();

export function subscribe(listener: () => void): () => void {
    listeners.add(listener);

    return () => listeners.delete(listener);
}

export function readDraft(nanoId: number): MessageDraft {
    const draft = drafts.get(nanoId) ?? restored(nanoId);

    drafts.set(nanoId, draft);

    return draft;
}

export function changeDraft(
    nanoId: number,
    change: (draft: MessageDraft) => Partial<MessageDraft>,
): void {
    const draft = readDraft(nanoId);
    const changed = { ...draft, ...change(draft) };

    drafts.set(nanoId, changed);
    remember(nanoId, changed);
    listeners.forEach((listener) => listener());
}

/** Move the draft out of the way of the next one while it's being sent. */
export function startSending(nanoId: number): Written {
    const { text, picks, answers } = readDraft(nanoId);
    const sending = { text, picks, answers };

    changeDraft(nanoId, () => ({
        sending,
        text: '',
        picks: [],
        answers: undefined,
        problem: undefined,
    }));

    return sending;
}

export function finishSending(nanoId: number): void {
    readDraft(nanoId).sending?.picks.forEach(release);
    changeDraft(nanoId, () => ({ sending: undefined }));
}

/** Put a message that didn't arrive back, before anything written since. */
export function returnSending(nanoId: number, problem: string): void {
    changeDraft(nanoId, ({ sending, text, picks, answers }) => ({
        sending: undefined,
        text: joined(sending?.text, text),
        picks: [...(sending?.picks ?? []), ...picks],
        answers: answers ?? sending?.answers,
        problem,
    }));
}

function joined(...texts: (string | undefined)[]): string {
    return texts.filter(Boolean).join('\n');
}

function nameOf(nanoId: number): string {
    return `${PREFIX}${nanoId}`;
}

/** Keep the words through a reload of the page, in this tab only. Files can't be kept that way. */
function remember(nanoId: number, { text, answers, sending }: MessageDraft): void {
    // A message on its way may not get there before the page is gone...
    const kept = {
        text: joined(sending?.text, text),
        answers: answers ?? sending?.answers,
    };

    try {
        if (kept.text || kept.answers) {
            sessionStorage.setItem(nameOf(nanoId), JSON.stringify(kept));
        } else {
            sessionStorage.removeItem(nameOf(nanoId));
        }
    } catch {
        // Without room or permission for it, the draft lasts as long as the page...
    }
}

function restored(nanoId: number): MessageDraft {
    try {
        const kept = JSON.parse(sessionStorage.getItem(nameOf(nanoId)) ?? '{}') as Partial<Written>;

        return { ...EMPTY, text: kept.text ?? '', answers: kept.answers };
    } catch {
        return EMPTY;
    }
}

/** Nothing someone was writing stays behind for the next person in this tab. */
export function forgetDrafts(): void {
    for (const { picks } of drafts.values()) {
        picks.forEach(release);
    }

    drafts.clear();

    try {
        // Also of chats nobody opened since the page was loaded...
        Object.keys(sessionStorage)
            .filter((name) => name.startsWith(PREFIX))
            .forEach((name) => sessionStorage.removeItem(name));
    } catch {
        // Nothing was kept without permission for it...
    }
}

/** Let go of picked files. The text stays, and so does a message that's being sent. */
export function leaveDraft(nanoId: number): void {
    readDraft(nanoId).picks.forEach(release);
    changeDraft(nanoId, () => ({ picks: [], problem: undefined }));
}
