import { router } from '@inertiajs/react';
import type { RequestPayload } from '@inertiajs/core';
import { use, useState } from 'react';
import type { MouseEvent, SubmitEvent } from 'react';

import { MESSAGE_BOX } from '@/lib/message';
import { ifOffline } from '@/lib/saves';
import { GoingOn } from '@/lib/use-answer';

/**
 * Sends a yes with something that someone wrote or picked. The card stays until the server took it, on
 * every page, or what they entered would be gone.
 */
export function useYes(nanoId: number, messageId: number) {
    const [sending, setSending] = useState(false);
    const [problem, setProblem] = useState<string>();
    const goOnFrom = use(GoingOn);

    function say(body: RequestPayload, event: SubmitEvent | MouseEvent) {
        const goOn = goOnFrom?.(messageId) ?? (() => document.getElementById(MESSAGE_BOX)?.focus());
        const byKeyboard = isByKeyboard(event);

        setProblem(undefined);
        router.post(`/nanos/${nanoId}/approvals`, body, {
            preserveScroll: true,
            preserveState: true,
            ...ifOffline(setProblem),
            onStart: () => setSending(true),
            onSuccess: () => {
                // The card takes the focus with it. By touch, this would open the keyboard...
                if (byKeyboard) {
                    goOn();
                }
            },
            onError: (errors) => setProblem(Object.values(errors)[0]),
            onHttpException: ({ status }) => {
                setProblem(
                    status === 409
                        ? 'This isn’t waiting any more, so your answer didn’t count. The chat says what came of it.'
                        : 'That didn’t go through. Try again in a moment.',
                );

                return false;
            },
            onFinish: () => setSending(false),
        });
    }

    return { say, sending, problem, setProblem };
}

function isByKeyboard({ nativeEvent }: SubmitEvent | MouseEvent): boolean {
    // Only a button that was pressed with the keyboard shows that it has the focus...
    return 'submitter' in nativeEvent
        ? (nativeEvent.submitter?.matches(':focus-visible') ?? false)
        : nativeEvent.detail === 0;
}
