import { choose, pick, release, shrink } from '@/lib/files';
import type { Picked } from '@/lib/files';
import type { Mention } from '@/lib/mentions';
import type { Answered } from '@/lib/replies';
import { forgetEdits } from '@/lib/queue-edits';

interface Written {
    text: string;
    picks: Picked[];
    /** The nanos picked from the list of mentions. */
    mentions: Mention[];
    /** The message it answers. */
    answers?: Answered;
    /** Whether the nano keeps at it until it's done. */
    keepsAt?: boolean;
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

/** Said where files were picked before the page was loaded again. */
export const FILES_GONE =
    'The page was loaded again, so the files you picked are gone. Add them again.';

const EMPTY: MessageDraft = { text: '', picks: [], mentions: [], preparing: 0 };

const PREFIX = 'draft-';

// Kept outside the page, by the chat's address, so a draft survives a look at another chat...
const drafts = new Map<string, MessageDraft>();
const listeners = new Set<() => void>();

/** Goes up when all drafts are forgotten, so nothing that was still getting ready ends up in a new one. */
let round = 0;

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

/**
 * Add files once they're small enough. `isWanted` says whether they still go there by then.
 * Someone else may be here by then too, and they never get them.
 */
export async function addFiles(
    chat: string,
    files: Promise<File[]>,
    isWanted: () => boolean,
): Promise<void> {
    const started = round;
    changeDraft(chat, ({ preparing }) => ({ preparing: preparing + 1 }));

    const ready = await files;

    if (started !== round) {
        return;
    }

    changeDraft(chat, ({ picks, preparing, problem }) => {
        const chosen = choose(isWanted() ? ready : [], picks.length);

        return {
            preparing: preparing - 1,
            picks: [...picks, ...chosen.files.map(pick)],
            problem: chosen.problem ?? problem,
        };
    });
}

/** Make them small first, because a photo over the limit may fit afterwards. */
export function shrinkAll(files: File[]): Promise<File[]> {
    return Promise.all(files.map((file) => shrink(file).catch(() => file)));
}

/** Move the draft out of the way of the next one while it's being sent. */
export function startSending(chat: string, shown?: Pick<Outgoing, 'after'>): Written {
    const { text, picks, mentions, answers, keepsAt } = readDraft(chat);
    const sending = { text, picks, mentions, answers, keepsAt };

    changeDraft(chat, () => ({
        sending,
        // One that's queued has no place in the chat yet...
        ...(shown && {
            outgoing: {
                ...sending,
                kind: 'said',
                key: 'outgoing',
                at: new Date().toISOString(),
                after: shown.after,
            },
        }),
        text: '',
        picks: [],
        mentions: [],
        answers: undefined,
        keepsAt: undefined,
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
function inOne({
    sending,
    text,
    mentions,
    answers,
    keepsAt,
}: MessageDraft): Omit<Written, 'picks'> {
    const joined = [sending?.text, text].filter(Boolean).join('\n');
    const moved = joined.length - text.length;

    return {
        text: joined,
        mentions: [
            ...(sending?.mentions ?? []),
            ...mentions.map((mention) => ({ ...mention, at: mention.at + moved })),
        ],
        answers: answers ?? sending?.answers,
        keepsAt: keepsAt ?? sending?.keepsAt,
    };
}

function nameOf(chat: string): string {
    return `${PREFIX}${chat}`;
}

/** Keep the words through a reload of the page, in this tab only. Of files, only how many there were. */
function remember(chat: string, draft: MessageDraft): void {
    // A message on its way may not get there before the page is gone...
    const files = draft.picks.length + (draft.sending?.picks.length ?? 0);
    const kept = { ...inOne(draft), ...(files > 0 && { files }) };

    try {
        if (kept.text || kept.answers || files > 0) {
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
        const kept = JSON.parse(sessionStorage.getItem(nameOf(chat)) ?? '{}') as Partial<
            Written & { files: number }
        >;

        return {
            ...EMPTY,
            text: kept.text ?? '',
            mentions: kept.mentions ?? [],
            answers: kept.answers,
            keepsAt: kept.keepsAt,
            ...(kept.files && { problem: FILES_GONE }),
        };
    } catch {
        return EMPTY;
    }
}

/** Nothing someone was writing stays behind for the next person in this tab. */
export function forgetDrafts(): void {
    forgetEdits();
    for (const { picks } of drafts.values()) {
        picks.forEach(release);
    }

    drafts.clear();
    round += 1;

    try {
        // Also of chats nobody opened since the page was loaded...
        Object.keys(sessionStorage)
            .filter((name) => name.startsWith(PREFIX))
            .forEach((name) => sessionStorage.removeItem(name));
    } catch {
        // Nothing was kept without permission for it...
    }
}

/** Whether files are picked in some chat, or a message is on its way. Neither lasts longer than the page. */
export function holdsFiles(): boolean {
    return [...drafts.values()].some(
        ({ picks, sending, preparing }) => picks.length > 0 || sending || preparing > 0,
    );
}

/** Let go of picked files. The text stays, and so does a message that's being sent. */
export function leaveDraft(chat: string): void {
    readDraft(chat).picks.forEach(release);
    changeDraft(chat, () => ({ picks: [], problem: undefined }));
}
