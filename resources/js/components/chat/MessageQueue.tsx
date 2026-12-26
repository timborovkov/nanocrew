import { useState, useSyncExternalStore } from 'react';

import QueuedLine from '@/components/chat/QueuedLine';
import QueuedEditor from '@/components/chat/QueuedEditor';
import Problem from '@/components/Problem';
import { Button } from '@/components/ui/button';
import { changeDraft } from '@/lib/drafts';
import { endEdit, readEdits, startEdit, subscribe, writeEdit } from '@/lib/queue-edits';
import type { Edit } from '@/lib/queue-edits';
import { queueStatus, resumeQueue } from '@/lib/queue';
import { useQueueDrag } from '@/lib/use-queue-drag';
import type { Queue } from '@/lib/types';
import { cn } from '@/lib/utils';

/** Where a dragged message would land. */
const LINE_ABOVE =
    'before:absolute before:inset-x-0 before:top-0 before:h-0.5 before:bg-foreground';
const LINE_BELOW = 'after:absolute after:inset-x-0 after:bottom-0 after:h-0.5 after:bg-foreground';

interface Props {
    /** The chat's address, such as `/nanos/1`. */
    chat: string;
    /** Who works on it: a nano's name, or everyone in a group. */
    who: string;
    queue: Queue;
    /** Puts the focus back where messages are written. */
    onLeave: () => void;
}

/** What someone queued, right above where they write, until its turn comes. */
export default function MessageQueue({ chat, who, queue, onLeave }: Props) {
    const read = () => readEdits(chat);
    const edits = useSyncExternalStore(subscribe, read, read);
    const [opened, setOpened] = useState<number>();
    const { messages, paused } = queue;
    const ids = messages.map(({ id }) => id).join();
    // About the list as it was, so it goes with the next change...
    const [problem, setProblem] = useState<{ text: string; ids: string }>();
    const say = (text: string | undefined) => setProblem(text ? { text, ids } : undefined);
    const { list, drag, grab } = useQueueDrag(say);
    // Its turn can come while it's being changed, and then the change must not get lost...
    const gone = edits.filter(({ message }) => !messages.some(({ id }) => id === message.id));
    const shown = problem?.ids === ids ? problem.text : undefined;
    const isListed = messages.length > 0 || gone.length > 0;

    if (!isListed && !shown) {
        return null;
    }

    function close(id: number) {
        endEdit(chat, id);
        say(undefined);
        onLeave();
    }

    /** Whatever they pressed is gone by now, and the focus with it. */
    function refocus(row?: number) {
        requestAnimationFrame(() => {
            const active = document.activeElement;

            if (active && active !== document.body && !active.closest('[role=menu]')) {
                return;
            }

            const rows = [...(list.current?.querySelectorAll<HTMLElement>('[data-more]') ?? [])];
            const next = row === undefined ? undefined : (rows[row] ?? rows.at(-1));

            if (next) {
                next.focus();
            } else if (!matchMedia('(pointer: coarse)').matches) {
                // A finger would only get the keyboard...
                onLeave();
            }
        });
    }

    const editor = ({ message, text }: Edit, isGone: boolean) => (
        <QueuedEditor
            key={message.id}
            message={message}
            who={who}
            text={text}
            isGone={isGone}
            focuses={message.id === opened}
            onText={(text) => writeEdit(chat, message.id, text)}
            onProblem={say}
            onClose={() => close(message.id)}
            onAnew={() => {
                changeDraft(chat, (draft) => ({
                    text: [draft.text, text].filter(Boolean).join('\n'),
                }));
                close(message.id);
            }}
        />
    );

    return (
        <section aria-label="Queued messages" className="chat-column pb-2">
            {isListed && (
                <div className="rounded-xl border bg-card">
                    <div className="flex min-h-9 items-center gap-2 py-1 pr-1 pl-3 text-body-sm">
                        <h2 className="shrink-0 font-medium">Queued</h2>
                        <p role="status" className="min-w-0 flex-1 text-muted-foreground">
                            {messages.length > 0 && queueStatus(queue, who)}
                        </p>
                        {paused && messages.length > 0 && (
                            <Button
                                variant="secondary"
                                size="sm"
                                onClick={() => resumeQueue(chat, say, refocus)}
                            >
                                Resume
                            </Button>
                        )}
                    </div>
                    {gone.map((edit) => (
                        <div key={edit.message.id} className="border-t">
                            {editor(edit, true)}
                        </div>
                    ))}
                    <ol
                        ref={list}
                        className="max-h-41 divide-y overflow-y-auto overscroll-contain rounded-b-xl border-t pointer-coarse:max-h-52"
                    >
                        {messages.map((message, index) => {
                            const edit = edits.find((edit) => edit.message.id === message.id);

                            return (
                                <li
                                    key={message.id}
                                    data-id={message.id}
                                    className={cn(
                                        'relative',
                                        drag?.gap === index && LINE_ABOVE,
                                        drag?.gap === messages.length &&
                                            index === messages.length - 1 &&
                                            LINE_BELOW,
                                    )}
                                >
                                    {edit ? (
                                        editor(edit, false)
                                    ) : (
                                        <QueuedLine
                                            message={message}
                                            messages={messages}
                                            isDragged={message.id === drag?.id}
                                            onGrab={grab}
                                            onEdit={() => {
                                                setOpened(message.id);
                                                startEdit(chat, message);
                                            }}
                                            onDeleted={() => refocus(index)}
                                            onSent={() => refocus()}
                                            onProblem={say}
                                        />
                                    )}
                                </li>
                            );
                        })}
                    </ol>
                </div>
            )}
            <Problem text={shown} className="mt-2" />
        </section>
    );
}
