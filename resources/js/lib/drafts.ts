import { choose, pick, release, shrink } from '@/lib/files';
import type { Picked } from '@/lib/files';
import { inOne } from '@/lib/replies';
import type { Answered, Words } from '@/lib/replies';
import { forgetNewNano } from '@/lib/new-nano-draft';
import { forgetEdits } from '@/lib/queue-edits';
import { forgetRoutineDrafts } from '@/lib/routine-drafts';
import { whenQuiet } from '@/lib/typing';

interface Written extends Words {
    picks: Picked[];
    /** Whether the nano keeps at it until it's done. */
    keepsAt?: boolean;
    /** Whether it's only for the people in a group, so no nano answers. It stays on for the next one. */
    forPeople?: boolean;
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

const EMPTY: MessageDraft = { text: '', picks: [], mentions: [], replies: [], preparing: 0 };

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

/** How long someone has to stop typing before the page hears of it, and how long that takes at most. */
const PAUSE = 300;
const LONGEST_WAIT = 2000;

/** The chats with words that aren't kept for a reload yet, and that the page hasn't heard of. */
const typedIn = new Set<string>();
let stopWaiting: (() => void) | undefined;

/**
 * The same for a letter that nothing on the page depends on. It's in the draft at once, but the page only
 * hears of it when they pause. So a letter changes nothing on the page but the box it's in.
 */
export function changeQuietly(
    chat: string,
    change: (draft: MessageDraft) => Partial<MessageDraft>,
): void {
    const draft = readDraft(chat);

    drafts.set(chat, { ...draft, ...change(draft) });
    typedIn.add(chat);
    stopWaiting ??= whenQuiet(tellTyped, PAUSE, LONGEST_WAIT);
}

/** Keep and tell what was typed until now. Also called as the page goes away. */
export function tellTyped(): void {
    stopWaiting?.();
    stopWaiting = undefined;

    if (typedIn.size === 0) {
        return;
    }

    typedIn.forEach((chat) => remember(chat, readDraft(chat)));
    typedIn.clear();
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
    const { text, picks, mentions, replies, keepsAt, forPeople } = readDraft(chat);
    const sending = { text, picks, mentions, replies, keepsAt, forPeople };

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
        replies: [],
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
        ...withSending(draft),
        sending: undefined,
        outgoing: undefined,
        picks: [...(draft.sending?.picks ?? []), ...draft.picks],
        problem,
    }));
}

/** The words that are on their way, with those written since after them. */
function withSending({
    sending,
    text,
    mentions,
    replies,
    keepsAt,
    forPeople,
}: MessageDraft): Omit<Written, 'picks'> {
    const { text: first, mentions: picked, replies: earlier } = sending ?? EMPTY;

    return {
        ...inOne({ text: first, mentions: picked, replies: earlier }, { text, mentions, replies }),
        keepsAt: keepsAt ?? sending?.keepsAt,
        // What was only for people never goes to a nano because it came back...
        forPeople: forPeople || sending?.forPeople,
    };
}

function nameOf(chat: string): string {
    return `${PREFIX}${chat}`;
}

/** Keep the words through a reload of the page, in this tab only. Of files, only how many there were. */
function remember(chat: string, draft: MessageDraft): void {
    // A message on its way may not get there before the page is gone...
    const files = draft.picks.length + (draft.sending?.picks.length ?? 0);
    const kept = { ...withSending(draft), ...(files > 0 && { files }) };

    try {
        if (kept.text || kept.replies.length > 0 || kept.forPeople || files > 0) {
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
            Written & {
                files: number;
                /** The only one a message could answer, in what an older version kept. */
                answers: Answered;
            }
        >;

        return {
            ...EMPTY,
            text: kept.text ?? '',
            mentions: kept.mentions ?? [],
            replies: kept.replies ?? (kept.answers ? [kept.answers] : []),
            keepsAt: kept.keepsAt,
            forPeople: kept.forPeople,
            ...(kept.files && { problem: FILES_GONE }),
        };
    } catch {
        return EMPTY;
    }
}

/** Nothing someone was writing stays behind for the next person in this tab. */
export function forgetDrafts(): void {
    forgetEdits();
    forgetRoutineDrafts();
    forgetNewNano();

    for (const { picks } of drafts.values()) {
        picks.forEach(release);
    }

    drafts.clear();
    typedIn.clear();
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
