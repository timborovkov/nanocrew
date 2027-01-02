import { PencilIcon, SendIcon, Trash2Icon, XIcon } from 'lucide-react';
import { useEffect, useRef, useState } from 'react';
import type { KeyboardEvent, MouseEvent } from 'react';

import CommentField from '@/components/artifacts/CommentField';
import CommentsSection from '@/components/artifacts/CommentsSection';
import Problem from '@/components/Problem';
import { Button } from '@/components/ui/button';
import { Spinner } from '@/components/ui/spinner';
import { replace } from '@/lib/focus';
import { MAX_COMMENTS, nameOfLines } from '@/lib/pull-comments';
import type { Lines, Placed } from '@/lib/pull-comments';
import { reveal } from '@/lib/reveal';
import { useTouch } from '@/lib/touch';
import type { PullCommentsState } from '@/lib/use-pull-comments';

interface Props {
    state: PullCommentsState;
    nanoName: string;
    /** Whether the changes are on screen, so it's known which lines are gone. */
    isLoaded: boolean;
    /** Show the changes as they are now. */
    onReload: () => void;
}

/** What someone is about to say about a pull request, until all of it goes to its nano as one message. */
export default function PullComments(props: Props) {
    return props.state.isOpen && <Pane {...props} />;
}

function Pane({ state, nanoName, isLoaded, onReload }: Props) {
    const { comments, text, current, started, isSending, problem } = state;
    const { about } = current;
    const isTouch = useTouch();
    const list = useRef<HTMLOListElement>(null);
    const count = comments.length;
    // What's in the field goes along, but nothing goes without a comment on some line...
    const hasLines =
        comments.some((one) => one.about && one.text.trim()) || (about && text.trim() !== '');
    const isFull = count >= MAX_COMMENTS;

    useEffect(() => {
        list.current?.parentElement?.scrollTo({ top: list.current.scrollHeight });
    }, [count]);

    return (
        <CommentsSection onClose={() => state.onOpen(false)}>
            {count > 0 && (
                <div data-scroller className="min-h-0 flex-1 overflow-y-auto px-2">
                    <ol ref={list} className="space-y-1 pb-2">
                        {comments.map((comment) => (
                            <li key={comment.key}>
                                <Comment
                                    comment={comment}
                                    isGone={
                                        isLoaded && !comment.rows && comment.about !== undefined
                                    }
                                    state={state}
                                />
                            </li>
                        ))}
                    </ol>
                </div>
            )}
            <div className="shrink-0 space-y-2 border-t px-5 py-3">
                {about && (
                    <div className="flex items-start gap-1">
                        <p className="chat-quote line-clamp-2 flex-1">{placeOf(about)}</p>
                        <Button
                            variant="ghost"
                            size="icon-xs"
                            aria-label="Comment on all of it"
                            onClick={state.onAll}
                        >
                            <XIcon />
                        </Button>
                    </div>
                )}
                {isFull ? (
                    <p className="text-body-sm text-muted-foreground">
                        {MAX_COMMENTS} comments fit in one message. Send these first.
                    </p>
                ) : (
                    <CommentField
                        label={about ? 'Comment on this' : 'Comment on all of it'}
                        action="Comment"
                        text={text}
                        isSaving={isSending}
                        started={started}
                        onText={state.onText}
                        onSubmit={state.onAdd}
                    />
                )}
                {!about && count === 0 && (
                    <p className="text-body-sm text-muted-foreground">
                        Press the number of a line to comment on it.
                    </p>
                )}
                {about && isTouch && !text && (
                    <p className="text-body-sm text-muted-foreground">
                        Tap another line to take in the ones up to it.
                    </p>
                )}
                <Problem text={problem} />
                {hasLines && <Send state={state} nanoName={nanoName} onReload={onReload} />}
            </div>
        </CommentsSection>
    );
}

/** Sends all of it. If that's about an older version, or nobody can tell, it's up to them. */
function Send({ state, nanoName, onReload }: Pick<Props, 'state' | 'nanoName' | 'onReload'>) {
    const { doubt, isSending, onSend } = state;
    const icon = isSending ? <Spinner /> : <SendIcon />;

    if (!doubt) {
        return (
            <div className="flex justify-end">
                <Button variant="secondary" size="sm" disabled={isSending} onClick={() => onSend()}>
                    {icon} Send to {nanoName}
                </Button>
            </div>
        );
    }

    return (
        <div className="space-y-2">
            <p role="status" className="text-body-sm text-muted-foreground">
                {doubt.kind === 'changed'
                    ? 'The pull request has changed since you looked.'
                    : doubt.text}
            </p>
            <div className="flex flex-wrap justify-end gap-2">
                <Button
                    variant="secondary"
                    size="sm"
                    disabled={isSending}
                    onClick={doubt.kind === 'changed' ? onReload : () => onSend()}
                >
                    {doubt.kind === 'changed' ? 'Show the new changes' : 'Try again'}
                </Button>
                <Button
                    variant="secondary"
                    size="sm"
                    disabled={isSending}
                    onClick={() => onSend({ anyway: true })}
                >
                    {icon} Send anyway
                </Button>
            </div>
        </div>
    );
}

const placeOf = (about: Lines) =>
    `${reveal(about.path.split('/').at(-1) ?? '')}, ${nameOfLines(about)}`;

interface CommentProps {
    comment: Placed;
    /** Whether its lines aren't among the changes any more. */
    isGone: boolean;
    state: PullCommentsState;
}

function Comment({ comment, isGone, state }: CommentProps) {
    const { key, about, text, rows } = comment;
    /** What it said before they began to change it. What they type counts right away, or sending would lose it. */
    const [before, setBefore] = useState<string>();
    const isEdited = before !== undefined;
    const pencil = useRef<HTMLButtonElement>(null);
    const where = about ? placeOf(about) : 'all of it';

    function close(said: string) {
        replace(
            () => {
                state.onChange(key, said);
                setBefore(undefined);
            },
            () => pencil.current,
        );
    }

    function cancelOnEscape(event: KeyboardEvent) {
        if (event.key === 'Escape' && isEdited) {
            event.preventDefault();
            close(before);
        }
    }

    function remove({ currentTarget }: MouseEvent<HTMLElement>) {
        const row = currentTarget.closest('li');
        const beside = row?.nextElementSibling ?? row?.previousElementSibling;
        const section = currentTarget.closest('section');

        replace(
            () => state.onRemove(key),
            () => (beside ?? section)?.querySelector('button'),
        );
    }

    return (
        <article className="space-y-1 rounded-xl px-3 py-2" onKeyDown={cancelOnEscape}>
            <div className="flex items-center gap-2">
                {about && rows ? (
                    <button
                        type="button"
                        title="Show where"
                        className="chat-quote line-clamp-2 flex-1 rounded-sm text-start outline-none hover:text-foreground focus-visible:ring-3 focus-visible:ring-ring/50 pointer-coarse:min-h-10"
                        onClick={() => state.onShow(key)}
                    >
                        {where}
                    </button>
                ) : (
                    <p className="chat-quote line-clamp-2 flex-1">{about ? where : 'All of it'}</p>
                )}
                {isGone && (
                    <span className="text-label whitespace-nowrap text-muted-foreground">
                        Changed since
                    </span>
                )}
                <Button
                    ref={pencil}
                    variant="ghost"
                    size="icon-xs"
                    aria-label={`Edit the comment on ${where}`}
                    aria-expanded={isEdited}
                    className="text-muted-foreground"
                    onClick={() => (isEdited ? close(before) : setBefore(text))}
                >
                    <PencilIcon />
                </Button>
                <Button
                    variant="ghost"
                    size="icon-xs"
                    aria-label={`Delete the comment on ${where}`}
                    className="text-muted-foreground"
                    onClick={remove}
                >
                    <Trash2Icon />
                </Button>
            </div>
            {isEdited ? (
                <CommentField
                    label={`Comment on ${where}`}
                    action="Save"
                    text={text}
                    isSaving={state.isSending}
                    started={1}
                    onText={(next) => state.onChange(key, next)}
                    onSubmit={() => close(text.trim())}
                />
            ) : (
                <p dir="auto" className="text-body wrap-anywhere whitespace-pre-wrap">
                    {text}
                </p>
            )}
        </article>
    );
}
