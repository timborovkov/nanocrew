import { useEffect, useRef, useState } from 'react';
import type { FormEvent, KeyboardEvent } from 'react';

import Problem from '@/components/Problem';
import { Button } from '@/components/ui/button';
import { addComment, keepDraft, MAX_COMMENT, readDraft } from '@/lib/comments';
import type { Place, Spot } from '@/lib/comments';
import { cn } from '@/lib/utils';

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
    const { place, revision, spot, answers, label, action, started = 0, onSaved } = props;
    const { page } = place;
    const [draft, setDraft] = useState(() => readDraft(page, answers));
    const [problem, setProblem] = useState<string>();
    const [isSaving, setSaving] = useState(false);
    const field = useRef<HTMLTextAreaElement>(null);

    useEffect(() => {
        if (started > 0) {
            field.current?.focus();
        }
    }, [started]);

    function write(text: string) {
        const next = { ...draft, text };
        setDraft(next);
        keepDraft(next, page, answers);
    }

    function send(event: FormEvent<HTMLFormElement>) {
        event.preventDefault();

        if (!draft.text.trim() || isSaving) {
            return;
        }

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

    function sendOnEnter(event: KeyboardEvent<HTMLTextAreaElement>) {
        if (event.key === 'Enter' && (event.metaKey || event.ctrlKey)) {
            event.currentTarget.form?.requestSubmit();
        }
    }

    return (
        <form onSubmit={send} className="space-y-2">
            <div className="flex items-end gap-2">
                <textarea
                    ref={field}
                    aria-label={label}
                    placeholder={label}
                    dir="auto"
                    rows={1}
                    maxLength={MAX_COMMENT}
                    readOnly={isSaving}
                    className={cn(
                        'field-sizing-content max-h-32 min-h-8 min-w-0 flex-1 resize-none rounded-lg px-3 py-1.5 text-base outline-none placeholder:text-muted-foreground focus-visible:ring-2 focus-visible:ring-ring/50 md:text-body pointer-coarse:min-h-10',
                        // The comment it's under has the other colour...
                        answers ? 'bg-background' : 'bg-muted dark:bg-accent',
                    )}
                    value={draft.text}
                    onChange={(event) => write(event.target.value)}
                    onKeyDown={sendOnEnter}
                />
                {draft.text.trim() && (
                    <Button type="submit" size="sm" disabled={isSaving}>
                        {action}
                    </Button>
                )}
            </div>
            <Problem text={problem} />
        </form>
    );
}
