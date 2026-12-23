import { router } from '@inertiajs/react';
import { ArrowUpIcon, PlusIcon, SquareIcon } from 'lucide-react';
import { useId, useRef } from 'react';
import type { ClipboardEvent, KeyboardEvent, RefObject } from 'react';

import Picks from '@/components/chat/Picks';
import ReplyChip from '@/components/chat/ReplyChip';
import SkillPicker, { useSkillPicker } from '@/components/chat/SkillPicker';
import { Button } from '@/components/ui/button';
import { Spinner } from '@/components/ui/spinner';
import { MAX_TEXT, MESSAGE_BOX } from '@/lib/message';
import type { MessageForm } from '@/lib/message';
import type { Nano } from '@/lib/types';

interface Props {
    nano: Nano;
    working: boolean;
    message: MessageForm;
    /** Where the text goes, for whatever else wants to put the focus there. */
    box: RefObject<HTMLTextAreaElement | null>;
}

/** Where a message is written, with its files and what's going on with the last one. */
export default function Composer({ nano, working, message, box }: Props) {
    const { text, picks, answers, sending, problem, canSend, write, add, remove, reply, send } =
        message;
    const skills = useSkillPicker(message);
    const chipId = useId();
    const label = `Message ${nano.name}`;

    return (
        <form
            className="chat-column pb-3 md:pb-4"
            onSubmit={(event) => {
                event.preventDefault();
                send();
            }}
        >
            {problem && (
                <p role="alert" className="mb-2 text-body-sm text-destructive">
                    {problem}
                </p>
            )}
            {sending && (
                <p
                    role="status"
                    className="mb-2 animate-in truncate text-body-sm text-muted-foreground delay-500 fill-mode-backwards fade-in"
                >
                    Sending {sending}
                </p>
            )}
            <SkillPicker {...skills.list} />
            <div className="chat-box focus-within:border-muted-foreground">
                {answers && (
                    <ReplyChip
                        id={chipId}
                        reply={answers}
                        nano={nano.name}
                        onCancel={() => {
                            reply(undefined);
                            box.current?.focus();
                        }}
                    />
                )}
                {picks.length > 0 && <Picks picks={picks} onRemove={remove} />}
                <div className="flex items-end gap-1">
                    <FileButton onFiles={add} />
                    <textarea
                        {...skills.control}
                        id={MESSAGE_BOX}
                        ref={box}
                        rows={1}
                        aria-describedby={answers && chipId}
                        aria-label={label}
                        placeholder={label}
                        maxLength={MAX_TEXT}
                        value={text}
                        onChange={({ target }) => write(target.value)}
                        onKeyDown={(event) => {
                            // Escape closes the list of skills before it gives up the reply...
                            if (skills.onKey(event)) {
                                return;
                            }

                            if (isSend(event)) {
                                event.preventDefault();
                                send();
                            } else if (answers && isCancel(event)) {
                                event.preventDefault();
                                reply(undefined);
                            }
                        }}
                        onPaste={(event) => {
                            const files = filesIn(event);

                            if (files.length > 0) {
                                event.preventDefault();
                                add(files);
                            }
                        }}
                        className="field-sizing-content max-h-52 min-h-8 min-w-0 flex-1 resize-none bg-transparent px-1 py-1.5 text-base/5 outline-none placeholder:text-muted-foreground md:text-body pointer-coarse:min-h-10 pointer-coarse:py-2.5"
                    />
                    {working && <StopButton nano={nano} />}
                    <Button
                        type="submit"
                        size="icon"
                        aria-label="Send"
                        disabled={!canSend}
                        className="disabled:bg-muted disabled:text-muted-foreground disabled:opacity-100"
                    >
                        {sending ? <Spinner /> : <ArrowUpIcon />}
                    </Button>
                </div>
            </div>
        </form>
    );
}

function FileButton({ onFiles }: { onFiles: (files: File[]) => void }) {
    const input = useRef<HTMLInputElement>(null);

    return (
        <>
            <Button
                variant="ghost"
                size="icon"
                aria-label="Add files"
                className="text-muted-foreground"
                onClick={() => input.current?.click()}
            >
                <PlusIcon />
            </Button>
            <input
                ref={input}
                hidden
                multiple
                type="file"
                aria-label="Files"
                onChange={({ target }) => {
                    onFiles(Array.from(target.files ?? []));
                    // Forget them here, so the same file can be chosen twice in a row...
                    target.value = '';
                }}
            />
        </>
    );
}

function StopButton({ nano }: { nano: Nano }) {
    function stop() {
        // Async, or it would cancel a message that's on its way...
        const options = { async: true, preserveScroll: true, preserveState: true };

        router.post(`/nanos/${nano.id}/stop`, {}, options);
    }

    return (
        <Button variant="secondary" size="icon" aria-label={`Stop ${nano.name}`} onClick={stop}>
            <SquareIcon className="size-3 fill-current" />
        </Button>
    );
}

/** Enter sends, unless it starts a new line or picks a word in an input method. */
function isSend({ key, shiftKey, nativeEvent }: KeyboardEvent): boolean {
    return key === 'Enter' && !shiftKey && !nativeEvent.isComposing;
}

/** Escape also closes the list of an input method. */
function isCancel({ key, nativeEvent }: KeyboardEvent): boolean {
    return key === 'Escape' && !nativeEvent.isComposing;
}

/** The files in what's pasted. Text copied from a document can bring a picture of itself along. */
function filesIn({ clipboardData }: ClipboardEvent): File[] {
    return clipboardData.types.includes('text/plain') ? [] : Array.from(clipboardData.files);
}
