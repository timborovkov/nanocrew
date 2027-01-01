import { SendIcon, XIcon } from 'lucide-react';
import { useEffect, useEffectEvent, useRef, useState } from 'react';
import type { KeyboardEvent } from 'react';

import CommentForm from '@/components/artifacts/CommentForm';
import CommentThread from '@/components/artifacts/CommentThread';
import Problem from '@/components/Problem';
import { Button } from '@/components/ui/button';
import { Spinner } from '@/components/ui/spinner';
import { handOver, nameOf, newIn } from '@/lib/comments';
import { coversChat } from '@/lib/media';
import { say } from '@/lib/toasts';
import type { CommentsState } from '@/lib/use-comments';
import { cn } from '@/lib/utils';

interface Props {
    state: CommentsState;
    /** The version on screen, for whoever may know. */
    revision?: number;
    nanoName: string;
    /** Whether they may have the nano see to what's new. */
    handsOver: boolean;
    /** Whether people from outside read these too, which those in the space have to know. */
    guestsRead?: boolean;
    className?: string;
}

/** What people say about an artifact, below it, so both are in sight. */
export default function CommentsPane(props: Props) {
    return props.state.isOpen && <Pane {...props} />;
}

function Pane(props: Props) {
    const { state, revision, nanoName, handsOver, guestsRead = false, className } = props;
    const { place, isReader, threads, chosen, spot, started, onOpen, onChoose, onSpot } = state;
    const [showsDone, setShowsDone] = useState(false);
    const [problem, setProblem] = useState<string>();
    const [isSending, setSending] = useState(false);
    const list = useRef<HTMLDivElement>(null);
    const done = threads.filter(({ comment }) => comment.is_done).length;
    const shown = showsDone ? threads : threads.filter(({ comment }) => !comment.is_done);
    const isNew = newIn(threads);
    const count = shown.length;

    // What someone wrote, or asked for, is in sight...
    const look = useEffectEvent(() => {
        const box = list.current;
        const element = box?.querySelector(`[data-thread="${chosen}"]`);

        if (element) {
            element.scrollIntoView({ block: 'nearest' });
        } else {
            box?.scrollTo({ top: box.scrollHeight });
        }
    });
    useEffect(() => look(), [chosen, count]);

    function send() {
        setSending(true);
        handOver(place, {
            onProblem: setProblem,
            onSaved: () => {
                // Beside it, the chat shows it already...
                if (coversChat()) {
                    say({ text: `Sent to ${nanoName}` });
                }
            },
            onFinish: () => setSending(false),
        });
    }

    function closeOnEscape(event: KeyboardEvent) {
        // Only this, and not the artifact too...
        if (event.key === 'Escape' && !event.defaultPrevented) {
            event.preventDefault();
            onOpen(false);
        }
    }

    return (
        <section
            aria-label="Comments"
            onKeyDown={closeOnEscape}
            className={cn(
                'flex max-h-[50%] shrink-0 flex-col border-t bg-card print:hidden',
                className,
            )}
        >
            <header className="flex shrink-0 items-center gap-1 py-1.5 pr-3 pl-5">
                <h3 className="min-w-0 flex-1 text-body font-medium">Comments</h3>
                {done > 0 && (
                    <Button
                        variant="ghost"
                        size="sm"
                        aria-pressed={showsDone}
                        onClick={() => setShowsDone(!showsDone)}
                    >
                        {showsDone ? 'Hide done' : `Show ${done} done`}
                    </Button>
                )}
                <Button
                    variant="ghost"
                    size="icon"
                    aria-label="Close comments"
                    onClick={() => onOpen(false)}
                >
                    <XIcon />
                </Button>
            </header>
            {shown.length > 0 && (
                <div ref={list} data-scroller className="min-h-0 flex-1 overflow-y-auto px-2">
                    <ol className="space-y-1 pb-2">
                        {shown.map((thread) => (
                            <li key={thread.comment.id} data-thread={thread.comment.id}>
                                <CommentThread
                                    thread={thread}
                                    place={place}
                                    isReader={isReader}
                                    revision={revision}
                                    isChosen={thread.comment.id === chosen}
                                    onChoose={() => onChoose(thread.comment.id)}
                                    onProblem={setProblem}
                                />
                            </li>
                        ))}
                    </ol>
                </div>
            )}
            <div className="shrink-0 space-y-2 border-t px-5 py-3">
                {spot && (
                    <div className="flex items-start gap-1">
                        <p className="chat-quote line-clamp-2 flex-1">{nameOf(spot)}</p>
                        <Button
                            variant="ghost"
                            size="icon-xs"
                            aria-label="Comment on all of it"
                            onClick={() => onSpot(undefined)}
                        >
                            <XIcon />
                        </Button>
                    </div>
                )}
                {isReader ? (
                    <p className="text-body-sm text-muted-foreground">
                        {count === 0 ? 'No comments yet. ' : ''}You can read what others say here,
                        but not add to it.
                    </p>
                ) : (
                    <CommentForm
                        place={place}
                        revision={revision}
                        spot={spot}
                        label={spot ? 'Comment on this' : 'Comment on all of it'}
                        action="Comment"
                        started={started}
                        onSaved={() => onSpot(undefined)}
                    />
                )}
                {guestsRead && (
                    <p className="text-body-sm text-muted-foreground">
                        Your guests read what’s said here from the day you first invited someone.
                    </p>
                )}
                <Problem text={problem} />
                {isNew > 0 && handsOver && (
                    <div className="flex items-center gap-2">
                        <p
                            role="status"
                            className="min-w-0 flex-1 text-body-sm text-muted-foreground"
                        >
                            {nanoName} hasn’t seen{' '}
                            {isNew === 1 ? 'one of these' : `${isNew} of these`}
                        </p>
                        <Button variant="secondary" size="sm" disabled={isSending} onClick={send}>
                            {isSending ? <Spinner /> : <SendIcon />} Send to {nanoName}
                        </Button>
                    </div>
                )}
            </div>
        </section>
    );
}
