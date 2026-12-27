import { router } from '@inertiajs/react';
import { use, useId, useState } from 'react';
import type { SubmitEvent } from 'react';

import { editsFrom, textsIn } from '@/lib/edits';
import type { EditedText } from '@/lib/edits';
import { MESSAGE_BOX } from '@/lib/message';
import { ifOffline } from '@/lib/saves';
import type { Question } from '@/lib/types';
import { GoingOn } from '@/lib/use-answer';

export type Edits = ReturnType<typeof useEdits>;

/**
 * Lets someone change what a nano wants to send before they say yes. The card stays until the server
 * took it, on every page, or a refused text would be gone.
 */
export function useEdits(nanoId: number, messageId: number, asked: Question[]) {
    const [texts, setTexts] = useState<EditedText[]>();
    const [sending, setSending] = useState(false);
    const [problem, setProblem] = useState<string>();
    const goOnFrom = use(GoingOn);
    const formId = useId();
    const buttonId = `${formId}-edit`;

    function begin() {
        setProblem(undefined);
        setTexts(textsIn(asked));
    }

    function cancel() {
        setTexts(undefined);
        // It's only there again after this...
        setTimeout(() => document.getElementById(buttonId)?.focus());
    }

    function change(changed: EditedText, text: string) {
        setTexts((before) =>
            before?.map((one) =>
                one.call === changed.call && one.field === changed.field ? { ...one, text } : one,
            ),
        );
    }

    function send(event: SubmitEvent) {
        event.preventDefault();

        if (!texts || sending) {
            return;
        }

        const body = {
            message_id: messageId,
            calls: asked.map(({ id }) => id),
            approve: true,
            edits: editsFrom(texts),
        };

        // Only a button that was pressed with the keyboard shows that it has the focus...
        const { submitter } = event.nativeEvent;
        const byKeyboard = submitter?.matches(':focus-visible') ?? false;
        const goOn = goOnFrom?.(messageId) ?? (() => document.getElementById(MESSAGE_BOX)?.focus());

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

    return { texts, formId, buttonId, sending, problem, begin, cancel, change, send };
}
