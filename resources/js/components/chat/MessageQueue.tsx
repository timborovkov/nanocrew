import { useState } from 'react';

import QueuedLine from '@/components/chat/QueuedLine';
import QueuedEditor from '@/components/chat/QueuedEditor';
import Problem from '@/components/Problem';
import { Button } from '@/components/ui/button';
import { changeDraft } from '@/lib/drafts';
import { queueStatus, resumeQueue } from '@/lib/queue';
import { useQueueDrag } from '@/lib/use-queue-drag';
import type { Queue, QueuedMessage } from '@/lib/types';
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
    const [editing, setEditing] = useState<QueuedMessage>();
    // Here, because the box moves out of the list once its message has gone...
    const [text, setText] = useState('');
    const [problem, setProblem] = useState<string>();
    const { list, drag, grab } = useQueueDrag(setProblem);
    const { messages, paused } = queue;
    // Its turn can come while it's being changed, and then the change must not get lost...
    const isGone = editing && !messages.some(({ id }) => id === editing.id);

    if (messages.length === 0 && !editing && !problem) {
        return null;
    }

    function close() {
        setEditing(undefined);
        setProblem(undefined);
        onLeave();
    }

    function edit(message: QueuedMessage) {
        setEditing(message);
        setText(message.text);
    }

    function writeAnew() {
        changeDraft(chat, (draft) => ({ text: [draft.text, text].filter(Boolean).join('\n') }));
        close();
    }

    const editor = editing && (
        <QueuedEditor
            key={editing.id}
            message={editing}
            text={text}
            isGone={isGone ?? false}
            onText={setText}
            onProblem={setProblem}
            onClose={close}
            onAnew={writeAnew}
        />
    );

    return (
        <section aria-label="Queued messages" className="chat-column pb-2">
            {(messages.length > 0 || editing) && (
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
                                onClick={() => resumeQueue(chat, setProblem)}
                            >
                                Resume
                            </Button>
                        )}
                    </div>
                    {isGone && <div className="border-t">{editor}</div>}
                    <ol
                        ref={list}
                        className="max-h-41 divide-y overflow-y-auto overscroll-contain rounded-b-xl border-t pointer-coarse:max-h-52"
                    >
                        {messages.map((message, index) => (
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
                                {message.id === editing?.id ? (
                                    editor
                                ) : (
                                    <QueuedLine
                                        message={message}
                                        messages={messages}
                                        isDragged={message.id === drag?.id}
                                        onGrab={grab}
                                        onEdit={() => edit(message)}
                                        onProblem={setProblem}
                                    />
                                )}
                            </li>
                        ))}
                    </ol>
                </div>
            )}
            <Problem text={problem} className="mt-2" />
        </section>
    );
}
