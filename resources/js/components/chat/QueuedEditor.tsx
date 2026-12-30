import { PaperclipIcon } from 'lucide-react';
import { useEffect, useRef } from 'react';

import QuoteLine from '@/components/chat/QuoteLine';
import { Button } from '@/components/ui/button';
import { MAX_TEXT, TOO_LONG } from '@/lib/message';
import { changeQueued, filesOf } from '@/lib/queue';
import { idsOf, namesIn } from '@/lib/replies';
import { isSend, useTouch } from '@/lib/touch';
import type { QueuedMessage } from '@/lib/types';

interface Props {
    message: QueuedMessage;
    /** What the nano is called. */
    who: string;
    text: string;
    /** Whether it was sent or deleted meanwhile, so it's too late for a change. */
    isGone: boolean;
    /** Whether they just chose to edit it. */
    focuses: boolean;
    onText: (text: string) => void;
    onProblem: (problem: string | undefined) => void;
    onClose: () => void;
    /** Takes the words along as a new message. */
    onAnew: () => void;
}

/** Where a queued message is changed. Its files stay with it. */
export default function QueuedEditor({
    message,
    who,
    text,
    isGone,
    focuses,
    onText,
    onProblem,
    onClose,
    onAnew,
}: Props) {
    const box = useRef<HTMLTextAreaElement>(null);
    const isTouch = useTouch();
    const files = filesOf(message);
    const ids = idsOf(message.replies);
    const names = namesIn(
        message.replies.map(({ original }) => original),
        who,
    );
    const isEmpty = text.trim() === '' && !files;

    useEffect(() => {
        if (focuses) {
            box.current?.focus();
        }
    }, [focuses]);

    function save() {
        if (isGone) {
            onAnew();
        } else if (text === message.text) {
            onClose();
        } else if (text.length > MAX_TEXT) {
            onProblem(TOO_LONG);
        } else if (!isEmpty) {
            changeQueued(message.id, text, onProblem, onClose);
        }
    }

    return (
        <form
            className="p-1.5"
            onSubmit={(event) => {
                event.preventDefault();
                save();
            }}
        >
            {message.replies.length > 0 && (
                <div className="space-y-1.5 px-1.5 pt-0.5 pb-2">
                    {message.replies.map((quote, index) => (
                        <QuoteLine key={ids[index]} quote={quote} nano={who} name={names[index]} />
                    ))}
                </div>
            )}
            <textarea
                ref={box}
                aria-label="Queued message"
                rows={1}
                value={text}
                onChange={({ target }) => onText(target.value)}
                onFocus={({ target }) => target.setSelectionRange(text.length, text.length)}
                onKeyDown={(event) => {
                    if (event.nativeEvent.isComposing) {
                        return;
                    }

                    if (isSend(event, isTouch)) {
                        event.preventDefault();
                        save();
                    } else if (event.key === 'Escape') {
                        event.preventDefault();
                        onClose();
                    }
                }}
                className="field-sizing-content max-h-40 w-full resize-none rounded-lg border border-input bg-background px-1.5 py-1.5 text-base/5 outline-none focus:border-muted-foreground md:text-body"
            />
            <div className="mt-1.5 flex flex-wrap items-center justify-end gap-1.5 pl-1.5">
                {isGone ? (
                    <p
                        role="alert"
                        className="min-w-0 flex-1 text-body-sm text-muted-foreground max-sm:basis-full"
                    >
                        It isn’t queued any more.
                    </p>
                ) : (
                    <span className="flex min-w-0 flex-1 items-center gap-1 text-body-sm text-muted-foreground">
                        {files && (
                            <>
                                <PaperclipIcon aria-hidden="true" className="size-3.5 shrink-0" />
                                <span className="truncate">{files}</span>
                            </>
                        )}
                    </span>
                )}
                <Button variant="ghost" size="sm" onClick={onClose}>
                    {isGone ? 'Discard' : 'Cancel'}
                </Button>
                <Button type="submit" variant="secondary" size="sm" disabled={isEmpty}>
                    {isGone ? 'Use as a new message' : 'Save'}
                </Button>
            </div>
        </form>
    );
}
