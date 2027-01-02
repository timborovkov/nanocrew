import { ArrowUpIcon, SquareIcon, XIcon } from 'lucide-react';
import { useEffect, useRef, useState } from 'react';
import type { FormEvent, KeyboardEvent } from 'react';

import GuestTurns from '@/components/guests/GuestTurns';
import Problem from '@/components/Problem';
import { Button } from '@/components/ui/button';
import { Textarea } from '@/components/ui/textarea';
import { stopAsGuest, WHY_NOT, writeAsGuest } from '@/lib/guest-chat';
import type { GuestChat } from '@/lib/guest-chat';
import { reveal } from '@/lib/reveal';
import { isSend, useTouch } from '@/lib/touch';

interface Props {
    page: number;
    chat: GuestChat;
    /** It stays when it's closed, with what they haven't sent yet. */
    isOpen: boolean;
    onClose: () => void;
}

/** Few enough left to say how many. */
const FEW = 5;

/** Where a guest writes to the nano that made the artifact. It covers that on a small screen. */
export default function GuestChatPanel({ page, chat, isOpen, onClose }: Props) {
    const { turns, left, why_not: whyNot } = chat;
    const nano = reveal(chat.nano);
    const reader = reveal(chat.reader ?? 'whoever invited you');
    const [text, setText] = useState('');
    const [problem, setProblem] = useState<string>();
    const [isSending, setIsSending] = useState(false);
    const log = useRef<HTMLDivElement>(null);
    const isTouch = useTouch();
    const isBusy = whyNot === 'busy';
    const reason = whyNot && WHY_NOT[whyNot];
    const said = turns.reduce((sum, { answers }) => sum + 1 + answers.length, 0);

    useEffect(() => {
        log.current?.scrollTo({ top: log.current.scrollHeight });
    }, [said, isOpen]);

    function send(event?: FormEvent) {
        event?.preventDefault();

        if (!text.trim() || isSending || isBusy) {
            return;
        }

        setIsSending(true);
        setProblem(undefined);
        // They may go on writing while it's on its way...
        setText('');
        void writeAsGuest(page, text)
            .then((why) => {
                setProblem(why);

                if (why) {
                    setText((more) => (more ? `${text}\n${more}` : text));
                }
            })
            .finally(() => setIsSending(false));
    }

    function onKeyDown(event: KeyboardEvent) {
        if (isSend(event, isTouch)) {
            event.preventDefault();
            send();
        }
    }

    return (
        <aside
            hidden={!isOpen}
            aria-label={`Chat with ${nano}`}
            className="flex w-full flex-col border-l bg-background max-lg:fixed max-lg:inset-0 max-lg:z-40 max-lg:border-0 lg:w-96 lg:shrink-0 print:hidden"
        >
            <header className="flex items-center gap-2 border-b px-4 py-2">
                <h2 className="min-w-0 flex-1 truncate text-body font-medium">{nano}</h2>
                <Button variant="ghost" size="icon" aria-label="Close the chat" onClick={onClose}>
                    <XIcon />
                </Button>
            </header>
            <div
                ref={log}
                role="log"
                aria-label="Messages"
                data-scroller
                className="min-h-0 flex-1 space-y-5 overflow-y-auto px-4 py-4"
            >
                <p className="text-body-sm text-muted-foreground">
                    {nano} is an AI that made this, and can only help with this here.{' '}
                    {chat.reader
                        ? `${reader} pays for it, and can read everything you write to it. Nobody else here can.`
                        : 'Nobody pays for it now.'}
                </p>
                <GuestTurns turns={turns} nano={nano} reader={reader} />
            </div>
            <form onSubmit={send} className="space-y-1.5 border-t px-4 py-3">
                <Problem text={problem} />
                {reason ? (
                    <p role="status" className="text-body-sm text-muted-foreground">
                        {reason}
                    </p>
                ) : (
                    <div className="flex items-end gap-2">
                        <Textarea
                            aria-label={`Write to ${nano}`}
                            placeholder={`Write to ${nano}`}
                            dir="auto"
                            rows={1}
                            maxLength={4000}
                            value={text}
                            className="max-h-40 min-h-9 flex-1 resize-none"
                            onChange={(event) => setText(event.target.value)}
                            onKeyDown={onKeyDown}
                        />
                        {isBusy ? (
                            <Button
                                type="button"
                                variant="secondary"
                                size="icon"
                                aria-label="Stop"
                                onClick={() => stopAsGuest(page)}
                            >
                                <SquareIcon />
                            </Button>
                        ) : (
                            <Button
                                type="submit"
                                size="icon"
                                aria-label="Send"
                                disabled={!text.trim() || isSending}
                            >
                                <ArrowUpIcon />
                            </Button>
                        )}
                    </div>
                )}
                {!reason && left <= FEW && (
                    <p className="text-label text-muted-foreground">
                        {left === 1 ? 'One more message for now' : `${left} more messages for now`}
                    </p>
                )}
            </form>
        </aside>
    );
}
