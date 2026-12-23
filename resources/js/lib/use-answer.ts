import { router } from '@inertiajs/react';
import { useState } from 'react';
import type { MouseEvent } from 'react';

import { MESSAGE_BOX } from '@/lib/message';
import type { Question } from '@/lib/types';

/** Answers what a nano waits for. `messageId` is the message the calls are in. */
export function useAnswer(nanoId: number, messageId: number, asked: Question[]) {
    const [sending, setSending] = useState(false);

    function answer(event: MouseEvent, approve: boolean, lasting?: 'always' | 'request') {
        const byKeyboard = event.detail === 0;

        router.post(
            `/nanos/${nanoId}/approvals`,
            // A provider can use the calls' IDs again later, so say which message they're in...
            {
                message_id: messageId,
                calls: asked.map(({ id }) => id),
                approve,
                always: lasting === 'always',
                for_request: lasting === 'request',
            },
            {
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
            },
        );
    }

    return { answer, sending };
}
