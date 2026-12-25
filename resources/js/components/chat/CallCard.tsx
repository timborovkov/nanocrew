import { PhoneIcon } from 'lucide-react';
import { useEffect, useRef, useState } from 'react';
import type { FormEvent } from 'react';

import Problem from '@/components/Problem';
import { Button } from '@/components/ui/button';
import { Input } from '@/components/ui/input';
import { callStatus, hangUp, numbered, speakerOf, writeToCall } from '@/lib/calls';
import type { CallLine, PhoneCall } from '@/lib/types';

interface Props {
    call: PhoneCall;
    /** What the nano is called. */
    name: string;
}

/** A call the nano is on, right above where its owner writes. They can read along and help. */
export default function CallCard({ call, name }: Props) {
    const [problem, setProblem] = useState<string>();

    return (
        <section aria-label={`Call with ${call.who}`} className="chat-column pb-2">
            <div className="rounded-xl border bg-card text-body-sm">
                <div className="flex items-center gap-2 py-1.5 pr-1.5 pl-3">
                    <PhoneIcon aria-hidden="true" className="size-4 shrink-0" />
                    <div className="min-w-0 flex-1 py-1">
                        <p className="truncate font-medium" title={call.number}>
                            {call.who}
                        </p>
                        <p role="status" className="wrap-anywhere text-muted-foreground">
                            {callStatus(call)}
                        </p>
                    </div>
                    <Button
                        variant="secondary"
                        size="sm"
                        onClick={() => {
                            setProblem(undefined);
                            hangUp(call.id, setProblem);
                        }}
                    >
                        Hang up
                    </Button>
                </div>
                {call.said.length > 0 && <Said call={call} name={name} />}
                {call.status !== 'ringing' && (
                    <Help call={call} name={name} onProblem={setProblem} />
                )}
            </div>
            <Problem text={problem} className="mt-2" />
        </section>
    );
}

/** What was said so far. It stays at the end, unless someone scrolled up to read. */
function Said({ call, name }: Props) {
    const box = useRef<HTMLOListElement>(null);
    const isAtEnd = useRef(true);
    const count = call.said.length;

    useEffect(() => {
        if (box.current && isAtEnd.current) {
            box.current.scrollTop = box.current.scrollHeight;
        }
    }, [count]);

    return (
        <ol
            ref={box}
            aria-label="What was said"
            // Someone without a mouse has to scroll it too...
            tabIndex={0}
            className="max-h-48 space-y-1.5 overflow-y-auto px-3 pb-2 outline-none focus-visible:ring-2 focus-visible:ring-ring"
            onScroll={({ currentTarget: { scrollTop, scrollHeight, clientHeight } }) => {
                isAtEnd.current = scrollHeight - scrollTop - clientHeight < 24;
            }}
        >
            {numbered(call.said).map(({ id, ...line }) => (
                <SaidLine key={id} line={line} speaker={speakerOf(line, name, call.who)} />
            ))}
        </ol>
    );
}

function SaidLine({ line, speaker }: { line: CallLine; speaker: string }) {
    if (!speaker) {
        return <li className="text-muted-foreground">{line.text}</li>;
    }

    return (
        <li dir="auto" className="wrap-anywhere">
            <span className="font-medium">{speaker}</span> {line.text}
            {line.cut_off && <span className="text-muted-foreground"> (interrupted)</span>}
        </li>
    );
}

function Help({ call, name, onProblem }: Props & { onProblem: (problem?: string) => void }) {
    const [text, setText] = useState('');
    const [isSending, setSending] = useState(false);

    function send(event: FormEvent) {
        event.preventDefault();

        if (!text.trim() || isSending) {
            return;
        }

        onProblem(undefined);
        setSending(true);
        writeToCall(call.id, text, {
            onDone: () => {
                setText('');
                setSending(false);
            },
            onProblem: (problem) => {
                onProblem(problem);
                setSending(false);
            },
        });
    }

    return (
        <form onSubmit={send} className="space-y-1.5 border-t p-1.5">
            {call.question && (
                <p role="alert" dir="auto" className="px-1.5 pt-1 font-medium wrap-anywhere">
                    {call.question}
                </p>
            )}
            <div className="flex items-center gap-1.5">
                <Input
                    aria-label={call.question ? 'Your answer' : `Tell ${name} something`}
                    placeholder={call.question ? 'Your answer' : `Only ${name} reads this`}
                    value={text}
                    autoComplete="off"
                    maxLength={1000}
                    dir="auto"
                    onChange={(event) => setText(event.target.value)}
                />
                <Button
                    type="submit"
                    variant="secondary"
                    size="sm"
                    disabled={!text.trim() || isSending}
                >
                    Send
                </Button>
            </div>
        </form>
    );
}
