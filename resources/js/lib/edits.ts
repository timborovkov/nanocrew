import { reveal, strip } from '@/lib/reveal';
import type { Question } from '@/lib/types';

/** A text in a call that waits, while its owner changes it. */
export interface EditedText {
    call: string;
    /** Which of the call's arguments it is. */
    field: string;
    label: string;
    text: string;
    /** Whether the nano wrote characters that nobody can see, which aren't in `text`. */
    hadHidden: boolean;
}

/** Whether there's anything in these that their owner can change before they say yes. */
export function mayEdit(asked: Question[]): boolean {
    return asked.some(({ editable = [] }) => editable.length > 0);
}

/** The texts to change, as the nano wrote them but without what can't be seen in a field. */
export function textsIn(asked: Question[]): EditedText[] {
    return asked.flatMap((question) =>
        (question.editable ?? []).map((field) => {
            const written = textOf(question, field);
            const text = strip(written);

            return {
                call: question.id,
                field,
                label: labelOf(question),
                text,
                hadHidden: text !== written,
            };
        }),
    );
}

function textOf({ arguments: given }: Question, field: string): string {
    const text = given[field];

    return typeof text === 'string' ? text : '';
}

function labelOf(question: Question): string {
    switch (question.tool) {
        case 'answer_mail':
            return `Answer to ${reveal(textOf(question, 'to'))}`;
        case 'write_mail':
            return `Mail to ${reveal(question.mail?.to.join(', ') ?? 'others')}`;
        default:
            return 'Text';
    }
}

/** What the server gets. Something pasted can hide characters too, and nobody saw those. */
export function editsFrom(texts: EditedText[]) {
    return texts.map(({ call, field, text }) => ({ call, field, text: strip(text) }));
}

/** The button that says yes to all of them, with the changes. */
export function yesTo(asked: Question[]): string {
    return asked.every((question) => mayEdit([question])) ? 'Send' : 'Allow with changes';
}
