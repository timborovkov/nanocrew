import { router } from '@inertiajs/react';
import { useEffect, useSyncExternalStore } from 'react';

import {
    addFiles,
    changeDraft,
    changeQuietly,
    finishSending,
    land,
    leaveDraft,
    readDraft,
    returnSending,
    shrinkAll,
    startSending,
    subscribe,
    tellTyped,
} from '@/lib/drafts';
import type { MessageDraft } from '@/lib/drafts';
import { fileCount, MAX_FILES, release } from '@/lib/files';
import type { Picked } from '@/lib/files';
import type { Outgoing } from '@/lib/drafts';
import { isPlainTyping, keepMentions } from '@/lib/mentions';
import type { Mention } from '@/lib/mentions';
import { answerNext, dropReply, MAX_REPLIES, pickedIn, rewrite, wholeText } from '@/lib/replies';
import type { Answered, Reply } from '@/lib/replies';
import { isSharing, takeFor, watchShares } from '@/lib/share';

/** The server has the same limit, in `messages.rs`. */
export const MAX_TEXT = 20_000;
/** The box takes more than that, or it would cut off what someone pastes without a word. */
export const TOO_LONG = 'That message is too long. Split it up.';

/** The ID of the field it's written in. */
export const MESSAGE_BOX = 'message-box';

const FAILED = 'Your message wasn’t sent. Try again.';
const UNREACHABLE = 'Your message wasn’t sent. Check your connection and try again.';
const SIGNED_OUT = 'Your message wasn’t sent, because you were signed out. Send it again.';

/** The message being written, and the files that go with it. */
export interface MessageForm {
    text: string;
    picks: Picked[];
    /** The IDs of the nanos picked from the list. */
    picked: number[];
    /** The messages it answers, each but the last with what's written under it. */
    replies: Reply[];
    /** All that's written, also under earlier ones. */
    whole: string;
    /** Whether the nano keeps at it until it's done. */
    keepsAt: boolean;
    /** Whether it's only for the people in a group. */
    forPeople: boolean;
    /** What's being sent right now, in a few words. */
    sending?: string;
    /** Why files were left out, or why the last send failed. */
    problem?: string;
    /** Whether there is nothing to send yet. */
    isEmpty: boolean;
    canSend: boolean;
    write: (text: string, cursor: number, mention?: Mention) => void;
    /** The same for what they type, which is in the box already. */
    type: (text: string, cursor: number) => void;
    add: (files: File[]) => void;
    remove: (pick: Picked) => void;
    /** Change what's written under an earlier one. `cursor` is where the change ended. */
    rewrite: (reply: number, text: string, cursor: number) => void;
    /** Don't answer that one after all. */
    dropReply: (reply: number) => void;
    keepAt: (isOn: boolean) => void;
    onlyForPeople: (isOn: boolean) => void;
    /** Say why it can't go, or nothing any more. */
    refuse: (problem: string | undefined) => void;
    /** A queued one waits until the work that's going on is done. */
    send: (options?: { queued: boolean }) => void;
}

/** How long a sent message takes to get to its place in the chat. The same as in motion.css. */
const FLIGHT = 240;

/** The chats on screen, by their address. */
const open = new Set<string>();

/**
 * For the page a chat is on: keeps the message being written there for as long as it's open, and gives back
 * the one that was just sent. Nothing else of it, or the whole chat would be drawn again with every key.
 */
export function useOpenChat(chat: string): Outgoing | undefined {
    const read = () => readDraft(chat).outgoing;

    useEffect(() => {
        open.add(chat);

        // What someone shared with this chat may only get here after the page was loaded again...
        const stop = watchShares(() => fill(chat, () => open.has(chat)));
        window.addEventListener('pagehide', tellTyped);

        return () => {
            stop();
            window.removeEventListener('pagehide', tellTyped);
            open.delete(chat);
            leave(chat);
        };
    }, [chat]);

    return useSyncExternalStore(subscribe, read, read);
}

/** The words of the message being written. */
export function useWords(chat: string): string {
    const read = () => readDraft(chat).text;

    return useSyncExternalStore(subscribe, read, read);
}

/** Change its words. `cursor` is where the change ended. A mention picked just now comes with it. */
export function writeIn(chat: string, text: string, cursor: number, mention?: Mention): void {
    changeDraft(chat, (draft) => ({
        text,
        mentions: keepMentions(draft.mentions, draft.text, text, cursor, mention),
    }));
}

/** What they type. The page only hears of it at once if something there may depend on it. */
function typeIn(chat: string, text: string, cursor: number): void {
    const { text: before, mentions } = readDraft(chat);

    if (mentions.length === 0 && isPlainTyping(before, text)) {
        changeQuietly(chat, () => ({ text }));
    } else {
        writeIn(chat, text, cursor);
    }
}

/**
 * Put the words in the box if they came from somewhere else. React would write into it again with every letter,
 * and extensions look through the page each time something in it changes. It goes by the draft, because what the
 * box was drawn with can be older than what they typed since.
 */
export function fillBox(box: HTMLTextAreaElement | null, chat: string): void {
    const { text } = readDraft(chat);

    if (box && box.value !== text) {
        box.value = text;
    }
}

export function addTo(chat: string, files: File[]): void {
    changeDraft(chat, () => ({ problem: undefined }));
    void addFiles(chat, shrinkAll(files), () => open.has(chat) || isSharing());
}

/**
 * The whole form, which is another one with every key. So only the message box uses it, and never what the
 * chat itself is in. `chat` is the address of the chat it goes to, such as `/nanos/1`, and `newest` the key
 * of what they wrote there last. `onSent` is called as soon as the message shows.
 */
export function useMessage(
    chat: string,
    newest: string | undefined,
    onSent: () => void,
): MessageForm {
    const read = () => readDraft(chat);
    const draft = useSyncExternalStore(subscribe, read, read);
    const canSend = isReady(draft);

    function remove(removed: Picked) {
        release(removed);
        changeDraft(chat, ({ picks }) => ({
            picks: picks.filter(({ id }) => id !== removed.id),
            problem: undefined,
        }));
    }

    function send({ queued = false }: { queued?: boolean } = {}) {
        // Words can have been put in since this was drawn...
        const latest = read();

        if (!isReady(latest)) {
            return;
        }

        const problem = whyTooMuch(latest);

        if (problem) {
            changeDraft(chat, () => ({ problem }));
        } else {
            post(chat, newest, queued);

            // Once it's on the page, where a queued one doesn't go yet...
            if (!queued) {
                requestAnimationFrame(onSent);
            }
        }
    }

    return {
        text: draft.text,
        picks: draft.picks,
        picked: pickedIn(draft),
        replies: draft.replies,
        whole: wholeText(draft),
        keepsAt: draft.keepsAt ?? false,
        forPeople: draft.forPeople ?? false,
        sending:
            draft.sending && (wholeText(draft.sending) || fileCount(draft.sending.picks.length)),
        problem: draft.problem,
        isEmpty: isBlank(draft),
        canSend,
        write: (text, cursor, mention) => writeIn(chat, text, cursor, mention),
        type: (text, cursor) => typeIn(chat, text, cursor),
        add: (files) => addTo(chat, files),
        remove,
        rewrite: (reply, text, cursor) =>
            changeDraft(chat, (draft) => rewrite(draft, reply, text, cursor)),
        dropReply: (reply) =>
            changeDraft(chat, (draft) => ({ ...dropReply(draft, reply), problem: undefined })),
        keepAt: (isOn) =>
            changeDraft(chat, () => ({ keepsAt: isOn || undefined, problem: undefined })),
        onlyForPeople: (isOn) =>
            changeDraft(chat, () => ({ forPeople: isOn || undefined, problem: undefined })),
        refuse: (problem) => changeDraft(chat, () => ({ problem })),
        send,
    };
}

/** Have the message being written answer another one from here on. */
export function answerWith(chat: string, answers: Answered): void {
    changeDraft(chat, (draft) =>
        draft.replies.length < MAX_REPLIES
            ? { ...answerNext(draft, answers), problem: undefined }
            : { problem: `One message can answer up to ${MAX_REPLIES} others.` },
    );
}

function isBlank({ text, replies, picks }: Pick<MessageDraft, 'text' | 'replies' | 'picks'>) {
    return wholeText({ text, replies }).trim() === '' && picks.length === 0;
}

function isReady(draft: MessageDraft): boolean {
    return !isBlank(draft) && !draft.sending && draft.preparing === 0;
}

/** Put what was shared with a chat in its message, after what's there. Only someone who presses Send sends it. */
export function fill(chat: string, isOpen: () => boolean): void {
    const shared = takeFor(chat);

    if (shared) {
        changeDraft(chat, ({ text }) => ({ text: [text, shared.text].filter(Boolean).join('\n') }));
        void addFiles(chat, shared.files, isOpen);
    }
}

/** Put words of ours in the message, after what's there. Only someone who presses Send sends them. */
export function suggest(chat: string, words: string): void {
    changeDraft(chat, ({ text }) => ({
        text: text.includes(words) ? text : [text.trimEnd(), words].filter(Boolean).join('\n'),
        problem: undefined,
    }));
    // Once the box is there, also when something covered it until now...
    setTimeout(() => document.getElementById(MESSAGE_BOX)?.focus());
}

/** Let go of picked files, unless they're only away to choose a chat for something they shared. */
export function leave(chat: string): void {
    if (!isSharing()) {
        leaveDraft(chat);
    }
}

/** A message that came back may be more than one can hold, together with what was added since. */
function whyTooMuch(draft: MessageDraft): string | undefined {
    const { picks, replies } = draft;

    if (picks.length > MAX_FILES) {
        return `Send at most ${MAX_FILES} files at a time.`;
    }

    if (replies.length > MAX_REPLIES) {
        return `One message can answer up to ${MAX_REPLIES} others.`;
    }

    return wholeText(draft).length > MAX_TEXT ? TOO_LONG : undefined;
}

/** Send the draft. It carries on if they open another page, and ends in exactly one way. */
function post(chat: string, newest: string | undefined, queued: boolean): void {
    const sent = startSending(chat, queued ? undefined : { after: newest });
    const { text, picks, replies, keepsAt, forPeople } = sent;
    const picked = pickedIn(sent);
    const start = performance.now();
    let isOver = false;

    const end = (problem?: string) => {
        if (isOver) {
            return;
        }

        isOver = true;

        if (problem) {
            returnSending(chat, problem);
        } else {
            finishSending(chat);
            setTimeout(() => land(chat, sent), FLIGHT - (performance.now() - start));
        }
    };

    router.post(
        `${chat}/messages`,
        {
            message: text,
            // The server expects a real upload in `files`, so leave it out when there is none...
            ...(picks.length > 0 && { files: picks.map(({ file }) => file) }),
            ...(picked.length > 0 && { mentions: picked }),
            ...(replies.length > 0 && {
                replies: replies.map(({ key, part, said }) => ({
                    to: key,
                    ...(part && { part }),
                    ...(said && { text: said }),
                })),
            }),
            ...(queued && { queued }),
            ...(keepsAt && { keep_at_it: true }),
            ...(forPeople && { for_people: true }),
        },
        {
            async: true,
            preserveScroll: true,
            preserveState: true,
            onSuccess: ({ component }) =>
                end(component.startsWith('Auth/') ? SIGNED_OUT : undefined),
            onError: (errors) => end(Object.values(errors)[0] ?? FAILED),
            onHttpException: ({ data }) => {
                end(messageIn(data) ?? FAILED);

                return false;
            },
            onNetworkError: () => {
                end(UNREACHABLE);

                return false;
            },
            onCancel: () => end(FAILED),
            // The server took it, but this page is from an older version of the app...
            onFinish: () => end(),
        },
    );
}

/** What the server's error page says. */
export function messageIn(page: unknown): string | undefined {
    const { props } = (page ?? {}) as { props?: { error?: { message?: string } } };

    return props?.error?.message;
}
