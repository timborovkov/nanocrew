import { useEffect, useRef } from 'react';
import type { FormEvent, KeyboardEvent } from 'react';

import Problem from '@/components/Problem';
import { Button } from '@/components/ui/button';
import { MAX_COMMENT } from '@/lib/comments';
import { cn } from '@/lib/utils';

interface Props {
    label: string;
    /** What the button says. */
    action: string;
    text: string;
    /** Whether it's under a comment, which has the usual colour of fields. */
    isInside?: boolean;
    isSaving?: boolean;
    /** It takes the focus each time this goes up. */
    started?: number;
    problem?: string;
    onText: (text: string) => void;
    onSubmit: () => void;
}

/** Where someone writes a comment, whatever it's about. */
export default function CommentField(props: Props) {
    const { label, action, text, isInside, isSaving = false, started = 0, problem } = props;
    const { onText, onSubmit } = props;
    const field = useRef<HTMLTextAreaElement>(null);

    useEffect(() => {
        if (started > 0) {
            const { current } = field;
            current?.focus();
            // They go on after what's there...
            current?.setSelectionRange(current.value.length, current.value.length);
        }
    }, [started]);

    function submit(event: FormEvent<HTMLFormElement>) {
        event.preventDefault();

        if (text.trim() && !isSaving) {
            onSubmit();
        }
    }

    function submitOnEnter(event: KeyboardEvent<HTMLTextAreaElement>) {
        if (event.key === 'Enter' && (event.metaKey || event.ctrlKey)) {
            event.currentTarget.form?.requestSubmit();
        }
    }

    return (
        <form onSubmit={submit} className="space-y-2">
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
                        isInside ? 'bg-background' : 'bg-muted dark:bg-accent',
                    )}
                    value={text}
                    onChange={(event) => onText(event.target.value)}
                    onKeyDown={submitOnEnter}
                />
                {text.trim() && (
                    <Button type="submit" size="sm" disabled={isSaving}>
                        {action}
                    </Button>
                )}
            </div>
            <Problem text={problem} />
        </form>
    );
}
