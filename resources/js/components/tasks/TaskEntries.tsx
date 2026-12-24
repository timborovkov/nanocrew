import { ChevronRightIcon, EllipsisIcon, Trash2Icon } from 'lucide-react';
import { memo, useState } from 'react';

import Markdown from '@/components/chat/Markdown';
import NewComment from '@/components/tasks/NewComment';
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
import {
    DropdownMenu,
    DropdownMenuContent,
    DropdownMenuItem,
    DropdownMenuTrigger,
} from '@/components/ui/dropdown-menu';
import { reveal } from '@/lib/reveal';
import { sayChange, writerOf } from '@/lib/tasks';
import type { TaskChange, TaskComment, TaskEntry } from '@/lib/tasks';
import { shortTime } from '@/lib/time';

/** How many of the last ones show at first. */
const SHOWN = 30;

interface Props {
    task: number;
    entries: TaskEntry[];
    you: string;
    /** Whether it was deleted, so nothing more can be said. */
    isGone: boolean;
    onTyping: (isTyping: boolean) => void;
    onRemove: (id: number) => void;
}

/** What people said about a task, and folded below that what happened to it. */
export default memo(function TaskEntries({
    task,
    entries,
    you,
    isGone,
    onTyping,
    onRemove,
}: Props) {
    const [isWhole, setWhole] = useState(false);
    const comments = entries.filter((entry) => entry.kind === 'comment');
    const changes = entries.filter((entry) => entry.kind === 'change');
    const shown = isWhole ? comments : comments.slice(-SHOWN);
    const earlier = comments.length - shown.length;

    return (
        <section aria-label="Comments and history" className="space-y-5">
            {earlier > 0 && (
                <Button variant="ghost" size="sm" onClick={() => setWhole(true)}>
                    Show {earlier} earlier
                </Button>
            )}
            {shown.length > 0 && (
                <ol className="space-y-5">
                    {shown.map((entry) => (
                        <li key={entry.id}>
                            <Comment comment={entry} isGone={isGone} onRemove={onRemove} />
                        </li>
                    ))}
                </ol>
            )}
            <NewComment task={task} you={you} isGone={isGone} onTyping={onTyping} />
            <details className="group/history">
                <summary className="flex w-fit cursor-pointer list-none items-center gap-1 rounded-md text-body-sm text-muted-foreground outline-none hover:text-foreground focus-visible:ring-3 focus-visible:ring-ring/50 pointer-coarse:min-h-10 [&::-webkit-details-marker]:hidden">
                    <ChevronRightIcon
                        aria-hidden="true"
                        className="size-3.5 group-open/history:rotate-90"
                    />
                    History
                    <span className="tabular-nums">{changes.length}</span>
                </summary>
                <ol className="mt-2 space-y-2 pl-4.5">
                    {changes.map((entry) => (
                        <li key={entry.id}>
                            <Change change={entry} />
                        </li>
                    ))}
                </ol>
            </details>
        </section>
    );
});

function When({ at }: { at: string }) {
    return (
        <time
            dateTime={at}
            title={new Date(at).toLocaleString()}
            className="text-label whitespace-nowrap text-muted-foreground"
        >
            {shortTime(at)}
        </time>
    );
}

function Change({ change }: { change: TaskChange }) {
    return (
        <div className="text-body-sm text-muted-foreground">
            <p className="wrap-anywhere">
                {writerOf(change)} {sayChange(change)} <When at={change.at} />
            </p>
            {change.note && (
                <p dir="auto" className="mt-1 border-l-2 pl-3 whitespace-pre-wrap wrap-anywhere">
                    {reveal(change.note)}
                </p>
            )}
        </div>
    );
}

interface CommentProps {
    comment: TaskComment;
    isGone: boolean;
    onRemove: (id: number) => void;
}

const Comment = memo(function Comment({ comment, isGone, onRemove }: CommentProps) {
    const [isAsking, setAsking] = useState(false);

    return (
        <article className="group/comment flex gap-3">
            <Face name={comment.nano ?? comment.person ?? ''} face={null} className="size-6" />
            <div className="min-w-0 flex-1">
                <header className="flex h-6 items-center gap-2">
                    <span className="min-w-0 truncate font-medium">{writerOf(comment)}</span>
                    <When at={comment.at} />
                    {comment.may_delete && !isGone && (
                        <DropdownMenu>
                            <DropdownMenuTrigger
                                render={
                                    <Button
                                        variant="ghost"
                                        size="icon-xs"
                                        aria-label={`More for the comment by ${writerOf(comment)}`}
                                        className="ml-auto text-muted-foreground opacity-0 group-hover/comment:opacity-100 focus-visible:opacity-100 aria-expanded:opacity-100 pointer-coarse:opacity-60"
                                    />
                                }
                            >
                                <EllipsisIcon className="size-4" />
                            </DropdownMenuTrigger>
                            <DropdownMenuContent align="end">
                                <DropdownMenuItem
                                    variant="destructive"
                                    onClick={() => setAsking(true)}
                                >
                                    <Trash2Icon /> Delete
                                </DropdownMenuItem>
                            </DropdownMenuContent>
                        </DropdownMenu>
                    )}
                </header>
                <Markdown text={reveal(comment.text)} />
            </div>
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
                                onRemove(comment.id);
                            }}
                        >
                            Delete comment
                        </AlertDialogAction>
                    </AlertDialogFooter>
                </AlertDialogContent>
            </AlertDialog>
        </article>
    );
});
