import { router } from '@inertiajs/react';
import { createContext, use, useState } from 'react';
import type { MouseEvent } from 'react';

import { MESSAGE_BOX } from '@/lib/message';
import type { Question } from '@/lib/types';

/** What goes to `/nanos/{nano}/approvals`. */
export interface Answer {
    [key: string]: number | string[] | boolean;
    /** A provider can use the calls' IDs again later, so this says which message they're in. */
    message_id: number;
    calls: string[];
    approve: boolean;
    always: boolean;
    for_request: boolean;
}

/** Sends answers another way than a chat does, for a page where people give many of them quickly. */
export const Answering = createContext<
    ((nanoId: number, answer: Answer, byKeyboard: boolean) => void) | null
>(null);

/** What takes the focus once a card is gone, on such a page. It's asked while the card is still there. */
export const GoingOn = createContext<((messageId: number) => () => void) | null>(null);

/** Answers what a nano waits for. `messageId` is the message the calls are in. */
export function useAnswer(nanoId: number, messageId: number, asked: Question[]) {
    const [sending, setSending] = useState(false);
    const send = use(Answering);

    function answer(event: MouseEvent, approve: boolean, lasting?: 'always' | 'request') {
        const byKeyboard = event.detail === 0;
        const body = {
            message_id: messageId,
            calls: asked.map(({ id }) => id),
            approve,
            always: lasting === 'always',
            for_request: lasting === 'request',
        };

        if (send) {
            send(nanoId, body, byKeyboard);

            return;
        }

        router.post(`/nanos/${nanoId}/approvals`, body, {
            preserveScroll: true,
            preserveState: true,
            onStart: () => setSending(true),
            onSuccess: () => {
                // The card takes the focus with it. By touch, this would open the keyboard...
                if (byKeyboard) {
                    document.getElementById(MESSAGE_BOX)?.focus();
                }
            },
            onFinish: () => setSending(false),
        });
    }

    return { answer, sending };
}
