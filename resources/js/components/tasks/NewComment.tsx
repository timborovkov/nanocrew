import { router } from '@inertiajs/react';
import { useRef, useState } from 'react';
import type { FormEvent } from 'react';

import Problem from '@/components/Problem';
import { Face } from '@/components/tasks/signs';
import { Button } from '@/components/ui/button';
import { formKey } from '@/lib/records';
import { inBackground, orSay } from '@/lib/saves';
import { problemOf, TASK_PROPS } from '@/lib/tasks';

interface Props {
    task: number;
    you: string;
    isGone: boolean;
    /** Whether there's anything in it. */
    onTyping: (isTyping: boolean) => void;
}

export default function NewComment({ task, you, isGone, onTyping }: Props) {
    // Only here, or every letter would draw the whole task again...
    const [text, setText] = useState('');
    const [problem, setProblem] = useState<string>();
    const [isSaving, setSaving] = useState(false);
    const key = useRef<string>(undefined);

    function type(next: string) {
        setText(next);
        onTyping(next.trim() !== '');
    }

    function send(event: FormEvent<HTMLFormElement>) {
        event.preventDefault();

        if (!text.trim() || isSaving || isGone) {
            return;
        }

        // The same key each time, so what got lost on the way back isn't added twice...
        key.current = key.current ?? formKey();
        router.post(
            `/tasks/${task}/comments`,
            { text, key: key.current },
            {
                ...inBackground,
                only: TASK_PROPS,
                ...orSay(setProblem),
                onStart: () => {
                    setProblem(undefined);
                    setSaving(true);
                },
                onSuccess: () => {
                    key.current = undefined;
                    type('');
                },
                onError: (errors) => {
                    setProblem(problemOf(errors));

                    // It's there now, so the next time they mean one more...
                    if ('added' in errors) {
                        key.current = undefined;
                    }
                },
                onFinish: () => setSaving(false),
            },
        );
    }

    return (
        <form onSubmit={send} className="flex gap-3">
            <Face name={you} face={null} className="mt-1.5 size-6" />
            <div className="min-w-0 flex-1 space-y-2">
                <div className="rounded-lg bg-muted px-3 py-2 has-focus-visible:ring-2 has-focus-visible:ring-ring/50 dark:bg-accent">
                    <textarea
                        aria-label="Add a comment"
                        placeholder="Write a comment"
                        dir="auto"
                        rows={1}
                        maxLength={5000}
                        readOnly={isSaving}
                        className="block field-sizing-content min-h-5 w-full resize-none bg-transparent text-base outline-none placeholder:text-muted-foreground md:text-body"
                        value={text}
                        onChange={(event) => type(event.target.value)}
                        onKeyDown={(event) => {
                            if (event.key === 'Enter' && (event.metaKey || event.ctrlKey)) {
                                event.currentTarget.form?.requestSubmit();
                            }
                        }}
                    />
                </div>
                <Problem text={problem} />
                {text.trim() && (
                    <Button type="submit" size="sm" disabled={isSaving || isGone}>
                        Comment
                    </Button>
                )}
            </div>
        </form>
    );
}
