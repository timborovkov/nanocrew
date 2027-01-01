import { CheckIcon, RotateCcwIcon, Trash2Icon } from 'lucide-react';
import { useState } from 'react';

import CommentForm from '@/components/artifacts/CommentForm';
import Markdown from '@/components/chat/Markdown';
import { Face } from '@/components/tasks/signs';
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
import { nameOf, removeComment, setDone } from '@/lib/comments';
import type { Comment, Thread } from '@/lib/comments';
import { reveal } from '@/lib/reveal';
import { writerOf } from '@/lib/tasks';
import { shortTime } from '@/lib/time';
import { cn } from '@/lib/utils';

interface Props {
    thread: Thread;
    page: number;
    /** The version on screen. */
    revision: number;
    /** Whether it's the one that someone looks at, so they can answer it. */
    isChosen: boolean;
    onChoose: () => void;
    onProblem: (problem?: string) => void;
}

/** One comment with what was said about it. */
export default function CommentThread(props: Props) {
    const { thread, page, revision, isChosen, onChoose, onProblem } = props;
    const { comment, answers } = thread;
    const { id, spot, is_done: isDone } = comment;
    const ways = { onProblem };

    return (
        <article className={cn('space-y-2 rounded-xl px-3 py-2', isChosen && 'bg-muted')}>
            {(spot || comment.revision !== revision) && (
                <p className="flex items-baseline gap-2">
                    {spot && (
                        <button
                            type="button"
                            title="Show where"
                            className="chat-quote line-clamp-2 flex-1 rounded-sm text-start outline-none hover:text-foreground focus-visible:ring-3 focus-visible:ring-ring/50"
                            onClick={onChoose}
                        >
                            {nameOf(spot)}
                        </button>
                    )}
                    {comment.revision !== revision && (
                        <span className="text-label whitespace-nowrap text-muted-foreground">
                            Version {comment.revision}
                        </span>
                    )}
                </p>
            )}
            <Said comment={comment} onProblem={onProblem} />
            {answers.map((answer) => (
                <Said key={answer.id} comment={answer} onProblem={onProblem} />
            ))}
            {isChosen ? (
                <div className="pl-8">
                    <CommentForm
                        page={page}
                        revision={revision}
                        answers={id}
                        label="Answer"
                        action="Answer"
                    />
                </div>
            ) : null}
            <div className="flex gap-1 pl-6">
                {!isChosen && (
                    <Button variant="ghost" size="xs" onClick={onChoose}>
                        Answer
                    </Button>
                )}
                <Button variant="ghost" size="xs" onClick={() => setDone(id, !isDone, ways)}>
                    {isDone ? <RotateCcwIcon /> : <CheckIcon />} {isDone ? 'Open again' : 'Done'}
                </Button>
            </div>
        </article>
    );
}

interface SaidProps {
    comment: Comment;
    onProblem: (problem?: string) => void;
}

function Said({ comment, onProblem }: SaidProps) {
    const name = writerOf(comment) || 'Someone who left';
    const [isAsking, setAsking] = useState(false);

    return (
        <div className="group/said flex gap-2">
            <Face name={comment.nano ?? comment.person ?? name} face={null} className="size-6" />
            <div className="min-w-0 flex-1">
                <p className="flex h-6 items-center gap-2">
                    <span className="min-w-0 truncate text-body-sm font-medium">{name}</span>
                    <time
                        dateTime={comment.at}
                        title={new Date(comment.at).toLocaleString()}
                        className="text-label whitespace-nowrap text-muted-foreground"
                    >
                        {shortTime(comment.at)}
                    </time>
                    {comment.may_delete && (
                        <Button
                            variant="ghost"
                            size="icon-xs"
                            aria-label={`Delete the comment by ${name}`}
                            className="ml-auto text-muted-foreground opacity-0 group-hover/said:opacity-100 focus-visible:opacity-100 pointer-coarse:opacity-60"
                            onClick={() => setAsking(true)}
                        >
                            <Trash2Icon />
                        </Button>
                    )}
                </p>
                <Markdown text={reveal(comment.text)} />
            </div>
            <AlertDialog open={isAsking} onOpenChange={setAsking}>
                <AlertDialogContent>
                    <AlertDialogHeader>
                        <AlertDialogTitle>Delete this comment?</AlertDialogTitle>
                        <AlertDialogDescription>
                            It’s gone for everyone{comment.parent === null && ', with its answers'},
                            and you can’t undo it.
                        </AlertDialogDescription>
                    </AlertDialogHeader>
                    <AlertDialogFooter>
                        <AlertDialogCancel>Cancel</AlertDialogCancel>
                        <AlertDialogAction
                            variant="destructive"
                            onClick={() => {
                                setAsking(false);
                                removeComment(comment.id, { onProblem });
                            }}
                        >
                            Delete comment
                        </AlertDialogAction>
                    </AlertDialogFooter>
                </AlertDialogContent>
            </AlertDialog>
        </div>
    );
}
