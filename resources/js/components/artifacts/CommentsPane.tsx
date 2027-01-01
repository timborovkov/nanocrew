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
import type { Nano } from '@/lib/types';
import type { CommentsState } from '@/lib/use-comments';

interface Props {
    state: CommentsState;
    page: number;
    /** The version on screen. */
    revision: number;
    nano: Nano;
}

/** What people say about an artifact, below it, so both are in sight. */
export default function CommentsPane(props: Props) {
    return props.state.isOpen && <Pane {...props} />;
}

function Pane({ state, page, revision, nano }: Props) {
    const { threads, chosen, spot, started, onOpen, onChoose, onSpot } = state;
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
        handOver(page, {
            onProblem: setProblem,
            onSaved: () => {
                // Beside it, the chat shows it already...
                if (coversChat()) {
                    say({ text: `Sent to ${nano.name}` });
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
            className="flex max-h-[50%] shrink-0 flex-col border-t bg-card print:hidden"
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
                                    page={page}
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
                <CommentForm
                    page={page}
                    revision={revision}
                    spot={spot}
                    label={spot ? 'Comment on this' : 'Comment on all of it'}
                    action="Comment"
                    started={started}
                    onSaved={() => onSpot(undefined)}
                />
                <Problem text={problem} />
                {isNew > 0 && !nano.archived_at && (
                    <div className="flex items-center gap-2">
                        <p
                            role="status"
                            className="min-w-0 flex-1 text-body-sm text-muted-foreground"
                        >
                            {nano.name} hasn’t seen{' '}
                            {isNew === 1 ? 'one of these' : `${isNew} of these`}
                        </p>
                        <Button variant="secondary" size="sm" disabled={isSending} onClick={send}>
                            {isSending ? <Spinner /> : <SendIcon />} Send to {nano.name}
                        </Button>
                    </div>
                )}
            </div>
        </section>
    );
}
