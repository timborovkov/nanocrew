import { router } from '@inertiajs/react';
import { useEffect, useRef, useSyncExternalStore } from 'react';

import {
    changeDraft,
    finishSending,
    leaveDraft,
    readDraft,
    returnSending,
    startSending,
    subscribe,
} from '@/lib/drafts';
import type { MessageDraft } from '@/lib/drafts';
import { choose, fileCount, MAX_FILES, pick, release, shrink } from '@/lib/files';
import type { Picked } from '@/lib/files';
import { keepMentions } from '@/lib/mentions';
import type { Mention } from '@/lib/mentions';
import type { Answered } from '@/lib/replies';

/** The server has the same limit, in `messages.rs`. */
export const MAX_TEXT = 20_000;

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
    /** The message it answers. */
    answers?: Answered;
    /** What's being sent right now, in a few words. */
    sending?: string;
    /** Why files were left out, or why the last send failed. */
    problem?: string;
    canSend: boolean;
    /** `cursor` is where the change ended. A mention picked just now comes with it. */
    write: (text: string, cursor: number, mention?: Mention) => void;
    add: (files: File[]) => void;
    remove: (pick: Picked) => void;
    /** Answer a message, or nothing in particular any more. */
    reply: (answers: Answered | undefined) => void;
    send: () => void;
}

/** `chat` is the address of the chat it goes to, such as `/nanos/1`. */
export function useMessage(chat: string, onSent: () => void): MessageForm {
    const read = () => readDraft(chat);
    const draft = useSyncExternalStore(subscribe, read, read);
    const isOpen = useRef(false);

    useEffect(() => {
        isOpen.current = true;

        return () => {
            isOpen.current = false;
            leaveDraft(chat);
        };
    }, [chat]);

    const canSend = isReady(draft);

    async function add(files: File[]) {
        changeDraft(chat, ({ preparing }) => ({ preparing: preparing + 1 }));

        // Shrink first, because a photo over the limit may fit afterwards...
        const smaller = await Promise.all(files.map(shrink));

        changeDraft(chat, ({ picks, preparing }) => {
            if (!isOpen.current) {
                return { preparing: preparing - 1 };
            }

            const chosen = choose(smaller, picks.length);

            return {
                preparing: preparing - 1,
                picks: [...picks, ...chosen.files.map(pick)],
                problem: chosen.problem,
            };
        });
    }

    function remove(removed: Picked) {
        release(removed);
        changeDraft(chat, ({ picks }) => ({
            picks: picks.filter(({ id }) => id !== removed.id),
            problem: undefined,
        }));
    }

    function send() {
        // Words can have been put in since this was drawn...
        const latest = read();

        if (!isReady(latest)) {
            return;
        }

        const problem = whyTooMuch(latest);

        if (problem) {
            changeDraft(chat, () => ({ problem }));
        } else {
            post(chat, () => {
                if (isOpen.current) {
                    onSent();
                }
            });
        }
    }

    return {
        text: draft.text,
        picks: draft.picks,
        picked: draft.mentions.map(({ id }) => id),
        answers: draft.answers,
        sending: draft.sending && (draft.sending.text || fileCount(draft.sending.picks.length)),
        problem: draft.problem,
        canSend,
        write: (text, cursor, mention) =>
            changeDraft(chat, (draft) => ({
                text,
                mentions: keepMentions(draft.mentions, draft.text, text, cursor, mention),
            })),
        add: (files) => void add(files),
        remove,
        reply: (answers) => changeDraft(chat, () => ({ answers, problem: undefined })),
        send,
    };
}

function isReady({ text, picks, sending, preparing }: MessageDraft): boolean {
    return (text.trim() !== '' || picks.length > 0) && !sending && preparing === 0;
}

/** A message that came back may be more than one can hold, together with what was added since. */
function whyTooMuch({ text, picks }: { text: string; picks: Picked[] }): string | undefined {
    if (picks.length > MAX_FILES) {
        return `Send at most ${MAX_FILES} files at a time.`;
    }

    return text.length > MAX_TEXT ? 'That message is too long. Split it up.' : undefined;
}

/** Send the draft. It carries on if they open another page, and ends in exactly one way. */
function post(chat: string, onSent: () => void): void {
    const { text, picks, mentions, answers } = startSending(chat);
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
            onSent();
        }
    };

    router.post(
        `${chat}/messages`,
        {
            message: text,
            // The server expects a real upload in `files`, so leave it out when there is none...
            ...(picks.length > 0 && { files: picks.map(({ file }) => file) }),
            ...(mentions.length > 0 && {
                mentions: [...new Set(mentions.map(({ id }) => id))],
            }),
            ...(answers && { reply_to: answers.key }),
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
function messageIn(page: unknown): string | undefined {
    const { props } = (page ?? {}) as { props?: { error?: { message?: string } } };

    return props?.error?.message;
}
