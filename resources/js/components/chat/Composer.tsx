// Adapted from Rakazo (https://github.com/elie222/rakazo), Apache-2.0. Changed for Nanocrew.
import { router } from '@inertiajs/react';
import { ArrowUpIcon, PlusIcon, SquareIcon } from 'lucide-react';
import { useRef } from 'react';
import type { ClipboardEvent, FormEvent, KeyboardEvent } from 'react';

import Picks from '@/components/chat/Picks';
import { Button } from '@/components/ui/button';
import { Spinner } from '@/components/ui/spinner';
import { MAX_TEXT, MESSAGE_BOX } from '@/lib/message';
import type { MessageForm } from '@/lib/message';
import type { Nano } from '@/lib/types';

interface Props {
    nano: Nano;
    working: boolean;
    message: MessageForm;
}

export default function Composer({ nano, working, message }: Props) {
    const chooser = useRef<HTMLInputElement>(null);

    function submit(event: FormEvent) {
        event.preventDefault();
        message.send();
    }

    function sendOnEnter(event: KeyboardEvent) {
        if (event.key === 'Enter' && !event.shiftKey && !event.nativeEvent.isComposing) {
            event.preventDefault();
            message.send();
        }
    }

    function pasteFiles(event: ClipboardEvent) {
        const files = [...event.clipboardData.files];

        // Copying from a document can put a picture of the text next to the text. Take the text...
        if (files.length > 0 && !event.clipboardData.types.includes('text/plain')) {
            event.preventDefault();
            message.add(files);
        }
    }

    return (
        <form
            onSubmit={submit}
            className="pointer-events-none relative z-10 -mt-7 px-3 pb-4 *:pointer-events-auto md:px-[max(1.5rem,calc((100%-60.5rem)/2))] md:pb-6"
        >
            {message.problem && (
                <p
                    role="alert"
                    className="mb-3 rounded-xl border border-destructive/40 bg-dialog px-4 py-2 text-body-sm text-destructive"
                >
                    {message.problem}
                </p>
            )}
            {message.sending && (
                <p
                    role="status"
                    className="mb-3 w-fit max-w-full animate-in truncate rounded-xl border bg-dialog px-4 py-2 text-body-sm text-muted-foreground delay-500 fill-mode-backwards fade-in"
                >
                    Sending {message.sending}
                </p>
            )}
            {message.picks.length > 0 && <Picks picks={message.picks} onRemove={message.remove} />}
            <div className="flex items-end gap-2 rounded-[26px] border bg-background p-2 focus-within:border-ring dark:bg-card">
                <input
                    ref={chooser}
                    type="file"
                    multiple
                    hidden
                    aria-label="Files"
                    onChange={(event) => {
                        message.add([...(event.target.files ?? [])]);
                        // So choosing the same file again still counts as a change...
                        event.target.value = '';
                    }}
                />
                <Button
                    variant="outline"
                    size="icon-lg"
                    aria-label="Add files"
                    className="rounded-full text-muted-foreground"
                    onClick={() => chooser.current?.click()}
                >
                    <PlusIcon />
                </Button>
                <textarea
                    id={MESSAGE_BOX}
                    aria-label={`Message ${nano.name}`}
                    placeholder={`Message ${nano.name}`}
                    value={message.text}
                    rows={1}
                    maxLength={MAX_TEXT}
                    onChange={(event) => message.write(event.target.value)}
                    onKeyDown={sendOnEnter}
                    onPaste={pasteFiles}
                    className="field-sizing-content max-h-52 min-h-9 min-w-0 flex-1 resize-none bg-transparent px-1 py-1.5 text-[16px]/6 outline-none placeholder:text-muted-foreground md:text-body-lg/6"
                />
                {working && (
                    <Button
                        variant="secondary"
                        size="icon-lg"
                        aria-label={`Stop ${nano.name}`}
                        className="rounded-full"
                        onClick={() =>
                            router.post(
                                `/nanos/${nano.id}/stop`,
                                {},
                                // A second visit that isn't async would cancel the first...
                                { async: true, preserveScroll: true, preserveState: true },
                            )
                        }
                    >
                        <SquareIcon className="fill-current" />
                    </Button>
                )}
                <Button
                    type="submit"
                    size="icon-lg"
                    aria-label="Send"
                    className="rounded-full"
                    disabled={!message.canSend}
                >
                    {message.sending ? <Spinner /> : <ArrowUpIcon />}
                </Button>
            </div>
        </form>
    );
}
