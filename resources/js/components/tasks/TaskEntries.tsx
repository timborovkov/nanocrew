import { router } from '@inertiajs/react';
import { Trash2Icon } from 'lucide-react';
import { useRef, useState } from 'react';
import type { FormEvent } from 'react';

import Problem from '@/components/Problem';
import {
    AlertDialog,
    AlertDialogAction,
    AlertDialogCancel,
    AlertDialogContent,
    AlertDialogDescription,
    AlertDialogFooter,
    AlertDialogHeader,
    AlertDialogTitle,
} from '@/components/ui/alert-dialog';
import { Button } from '@/components/ui/button';
import { Textarea } from '@/components/ui/textarea';
import { formKey } from '@/lib/records';
import { reveal } from '@/lib/reveal';
import { inBackground, orSay } from '@/lib/saves';
import { problemOf, sayChange, TASK_PROPS, writerOf } from '@/lib/tasks';
import type { TaskChange, TaskComment, TaskDetail } from '@/lib/tasks';
import { shortTime } from '@/lib/time';

/** How many of the last ones show at first. */
const SHOWN = 30;

interface Props {
    task: TaskDetail;
    comment: string;
    onComment: (text: string) => void;
    onRemove: (id: number) => void;
}

/** What people said about a task and what happened to it, in one line of time. */
export default function TaskEntries({ task, comment, onComment, onRemove }: Props) {
    const [isWhole, setWhole] = useState(false);
    const entries = isWhole ? task.entries : task.entries.slice(-SHOWN);
    const earlier = task.entries.length - entries.length;

    return (
        <section aria-labelledby="activity" className="space-y-3 border-t pt-4">
            <h3 id="activity" className="text-body font-medium">
                Comments and history
            </h3>
            {earlier > 0 && (
                <Button variant="ghost" size="sm" onClick={() => setWhole(true)}>
                    Show {earlier} earlier
                </Button>
            )}
            <ol className="space-y-2.5">
                {entries.map((entry) => (
                    <li key={`${entry.kind}-${entry.id}`}>
                        {entry.kind === 'comment' ? (
                            <Comment comment={entry} onRemove={() => onRemove(entry.id)} />
                        ) : (
                            <Change change={entry} />
                        )}
                    </li>
                ))}
            </ol>
            <NewComment task={task.id} text={comment} onText={onComment} />
        </section>
    );
}

function When({ at }: { at: string }) {
    return (
        <time dateTime={at} title={new Date(at).toLocaleString()} className="whitespace-nowrap">
            {shortTime(at)}
        </time>
    );
}

function Change({ change }: { change: TaskChange }) {
    return (
        <div className="text-body-sm text-muted-foreground">
            <p className="wrap-anywhere">
                {writerOf(change)} {sayChange(change)} · <When at={change.at} />
            </p>
            {change.note && (
                <p dir="auto" className="mt-1 border-l-2 pl-3 whitespace-pre-wrap wrap-anywhere">
                    {reveal(change.note)}
                </p>
            )}
        </div>
    );
}

function Comment({ comment, onRemove }: { comment: TaskComment; onRemove: () => void }) {
    const [isAsking, setAsking] = useState(false);

    return (
        <article className="rounded-lg border px-3 py-2">
            <header className="flex min-h-7 items-center gap-2 text-body-sm text-muted-foreground">
                <span className="min-w-0 truncate font-medium text-foreground">
                    {writerOf(comment)}
                </span>
                <When at={comment.at} />
                {comment.may_delete && (
                    <Button
                        variant="destructive-ghost"
                        size="icon-sm"
                        aria-label="Delete this comment"
                        className="-mr-1.5 ml-auto"
                        onClick={() => setAsking(true)}
                    >
                        <Trash2Icon />
                    </Button>
                )}
            </header>
            <p dir="auto" className="text-body whitespace-pre-wrap wrap-anywhere">
                {reveal(comment.text)}
            </p>
            <AlertDialog open={isAsking} onOpenChange={setAsking}>
                <AlertDialogContent>
                    <AlertDialogHeader>
                        <AlertDialogTitle>Delete this comment?</AlertDialogTitle>
                        <AlertDialogDescription>
                            It’s gone for everyone, and you can’t undo it.
                        </AlertDialogDescription>
                    </AlertDialogHeader>
                    <AlertDialogFooter>
                        <AlertDialogCancel>Cancel</AlertDialogCancel>
                        <AlertDialogAction
                            variant="destructive"
                            onClick={() => {
                                setAsking(false);
                                onRemove();
                            }}
                        >
                            Delete comment
                        </AlertDialogAction>
                    </AlertDialogFooter>
                </AlertDialogContent>
            </AlertDialog>
        </article>
    );
}

interface NewCommentProps {
    task: number;
    text: string;
    onText: (text: string) => void;
}

function NewComment({ task, text, onText }: NewCommentProps) {
    const [problem, setProblem] = useState<string>();
    const [isSaving, setSaving] = useState(false);
    const key = useRef<string>(undefined);

    function send(event: FormEvent<HTMLFormElement>) {
        event.preventDefault();

        if (!text.trim() || isSaving) {
            return;
        }

        // The same key each time, so what got lost on the way back isn't added twice...
        key.current ??= formKey();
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
                    onText('');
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
        <form onSubmit={send} className="space-y-2">
            <Textarea
                aria-label="Add a comment"
                placeholder="Add a comment"
                dir="auto"
                maxLength={5000}
                readOnly={isSaving}
                value={text}
                onChange={(event) => onText(event.target.value)}
                onKeyDown={(event) => {
                    if (event.key === 'Enter' && (event.metaKey || event.ctrlKey)) {
                        event.currentTarget.form?.requestSubmit();
                    }
                }}
            />
            <Problem text={problem} />
            <div className="flex justify-end">
                <Button type="submit" variant="secondary" disabled={!text.trim()}>
                    Comment
                </Button>
            </div>
        </form>
    );
}
