import { useId, useState } from 'react';
import type { SubmitEvent } from 'react';

import { editsFrom, textsIn } from '@/lib/edits';
import type { EditedText } from '@/lib/edits';
import type { Question } from '@/lib/types';
import { useYes } from '@/lib/use-yes';

export type Edits = ReturnType<typeof useEdits>;

/**
 * Lets someone change what a nano wants to send before they say yes. The card stays until the server
 * took it, on every page, or a refused text would be gone.
 */
export function useEdits(nanoId: number, messageId: number, asked: Question[]) {
    const [texts, setTexts] = useState<EditedText[]>();
    const { say, sending, problem, setProblem } = useYes(nanoId, messageId);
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

        say(
            {
                message_id: messageId,
                calls: asked.map(({ id }) => id),
                approve: true,
                edits: editsFrom(texts),
            },
            event,
        );
    }

    return { texts, formId, buttonId, sending, problem, begin, cancel, change, send };
}
