import { useState } from 'react';

import CommentField from '@/components/artifacts/CommentField';
import { addComment, keepDraft, readDraft } from '@/lib/comments';
import type { Place, Spot } from '@/lib/comments';

interface Props {
    place: Place;
    /** The version on screen, for whoever may know. */
    revision?: number;
    spot?: Spot;
    /** The comment it answers. */
    answers?: number;
    label: string;
    /** What the button says. */
    action: string;
    /** It takes the focus each time this goes up. */
    started?: number;
    onSaved?: () => void;
}

/** Where a comment or an answer is written. */
export default function CommentForm(props: Props) {
    const { place, revision, spot, answers, label, action, started, onSaved } = props;
    const { page } = place;
    const [draft, setDraft] = useState(() => readDraft(page, answers));
    const [problem, setProblem] = useState<string>();
    const [isSaving, setSaving] = useState(false);

    function write(text: string) {
        const next = { ...draft, text };
        setDraft(next);
        keepDraft(next, page, answers);
    }

    function send() {
        setSaving(true);
        addComment(
            place,
            { ...draft, revision, spot, answers },
            {
                onProblem: setProblem,
                onSaved: () => {
                    keepDraft({ ...draft, text: '' }, page, answers);
                    setDraft(readDraft(page, answers));
                    onSaved?.();
                },
                onFinish: () => setSaving(false),
            },
        );
    }

    return (
        <CommentField
            label={label}
            action={action}
            text={draft.text}
            // The comment it's under has the other colour...
            isInside={answers !== undefined}
            isSaving={isSaving}
            started={started}
            problem={problem}
            onText={write}
            onSubmit={send}
        />
    );
}
