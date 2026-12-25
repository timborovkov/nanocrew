import { release } from '@/lib/files';
import type { Picked } from '@/lib/files';
import type { Mention } from '@/lib/mentions';
import type { Answered } from '@/lib/replies';

interface Written {
    text: string;
    picks: Picked[];
    /** The nanos picked from the list of mentions. */
    mentions: Mention[];
    /** The message it answers. */
    answers?: Answered;
}

/** A message that's shown in the chat from the moment it's sent. */
export interface Outgoing extends Written {
    kind: 'said';
    key: 'outgoing';
    /** When it was sent. */
    at: string;
    /** Their newest message before it, which tells when this one is there. */
    after?: string;
}

/** The message someone is writing in one chat. */
export interface MessageDraft extends Written {
    /** What's on its way to the server. It comes back here if it doesn't get there. */
    sending?: Written;
    /** The same, until the chat has it and it has come to rest there. */
    outgoing?: Outgoing;
    /** How many times files were added that aren't ready yet. */
    preparing: number;
    problem?: string;
}

const EMPTY: MessageDraft = { text: '', picks: [], mentions: [], preparing: 0 };

const PREFIX = 'draft-';

// Kept outside the page, by the chat's address, so a draft survives a look at another chat...
const drafts = new Map<string, MessageDraft>();
const listeners = new Set<() => void>();

export function subscribe(listener: () => void): () => void {
    listeners.add(listener);

    return () => listeners.delete(listener);
}

export function readDraft(chat: string): MessageDraft {
    const draft = drafts.get(chat) ?? restored(chat);

    drafts.set(chat, draft);

    return draft;
}

export function changeDraft(
    chat: string,
    change: (draft: MessageDraft) => Partial<MessageDraft>,
): void {
    const draft = readDraft(chat);
    const changed = { ...draft, ...change(draft) };

    drafts.set(chat, changed);
    remember(chat, changed);
    listeners.forEach((listener) => listener());
}

/** Move the draft out of the way of the next one while it's being sent. */
export function startSending(chat: string, after?: string): Written {
    const { text, picks, mentions, answers } = readDraft(chat);
    const sending = { text, picks, mentions, answers };

    changeDraft(chat, () => ({
        sending,
        outgoing: {
            ...sending,
            kind: 'said',
            key: 'outgoing',
            at: new Date().toISOString(),
            after,
        },
        text: '',
        picks: [],
        mentions: [],
        answers: undefined,
        problem: undefined,
    }));

    return sending;
}

export function finishSending(chat: string): void {
    changeDraft(chat, () => ({ sending: undefined }));
}

/** The chat shows the message itself from now on. */
export function land(chat: string, sent: Written): void {
    sent.picks.forEach(release);
    changeDraft(chat, ({ outgoing }) => ({
        // Another one may have left since...
        outgoing:
            outgoing?.text === sent.text && outgoing.picks === sent.picks ? undefined : outgoing,
    }));
}

/** Put a message that didn't arrive back, before anything written since. */
export function returnSending(chat: string, problem: string): void {
    changeDraft(chat, (draft) => ({
        ...inOne(draft),
        sending: undefined,
        outgoing: undefined,
        picks: [...(draft.sending?.picks ?? []), ...draft.picks],
        problem,
    }));
}

/** The words that are on their way, with those written since after them. */
function inOne({ sending, text, mentions, answers }: MessageDraft): Omit<Written, 'picks'> {
    const joined = [sending?.text, text].filter(Boolean).join('\n');
    const moved = joined.length - text.length;

    return {
        text: joined,
        mentions: [
            ...(sending?.mentions ?? []),
            ...mentions.map((mention) => ({ ...mention, at: mention.at + moved })),
        ],
        answers: answers ?? sending?.answers,
    };
}

function nameOf(chat: string): string {
    return `${PREFIX}${chat}`;
}

/** Keep the words through a reload of the page, in this tab only. Files can't be kept that way. */
function remember(chat: string, draft: MessageDraft): void {
    // A message on its way may not get there before the page is gone...
    const kept = inOne(draft);

    try {
        if (kept.text || kept.answers) {
            sessionStorage.setItem(nameOf(chat), JSON.stringify(kept));
        } else {
            sessionStorage.removeItem(nameOf(chat));
        }
    } catch {
        // Without room or permission for it, the draft lasts as long as the page...
    }
}

function restored(chat: string): MessageDraft {
    try {
        const kept = JSON.parse(sessionStorage.getItem(nameOf(chat)) ?? '{}') as Partial<Written>;

        return {
            ...EMPTY,
            text: kept.text ?? '',
            mentions: kept.mentions ?? [],
            answers: kept.answers,
        };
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
export function leaveDraft(chat: string): void {
    readDraft(chat).picks.forEach(release);
    changeDraft(chat, () => ({ picks: [], problem: undefined }));
}
