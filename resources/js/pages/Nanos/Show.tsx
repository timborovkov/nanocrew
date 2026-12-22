import { Head, Link, router, usePoll } from '@inertiajs/react';
import { useEffect, useRef, useState } from 'react';
import type { FormEvent, KeyboardEvent } from 'react';

import CommandBlock from '@/components/CommandBlock';
import type { Used } from '@/components/CommandBlock';
import { buttonClass, inputClass, quietButtonClass } from '@/components/Field';
import Glyph from '@/components/Glyph';
import NanoSettings from '@/components/NanoSettings';
import type { Nano } from '@/components/NanoSettings';
import { streamTurn } from '@/lib/turn';
import type { Approval, TurnEvent } from '@/lib/turn';

interface Said {
    kind: 'said';
    by: string;
    text: string;
}

type Entry = Said | Used;

interface Props {
    nano: Nano;
    entries: Entry[];
    approvals: Approval[];
    busy: boolean;
}

export default function Show(props: Props) {
    const { nano } = props;
    const [live, setLive] = useState<Entry[] | null>(null);
    const [error, setError] = useState('');
    const [message, setMessage] = useState('');
    const end = useRef<HTMLDivElement>(null);

    const streaming = live !== null;
    const busy = streaming || props.busy;
    const entries = live ?? props.entries;
    const approvals = streaming ? [] : props.approvals;

    // A turn started in another tab, or before a reload, is still running on the server...
    const { start, stop } = usePoll(2000, { only: ['entries', 'approvals', 'busy'] }, { autoStart: false });

    useEffect(() => {
        if (props.busy && !streaming) {
            start();
        } else {
            stop();
        }

        return stop;
    }, [props.busy, streaming, start, stop]);

    useEffect(() => {
        end.current?.scrollIntoView({ block: 'end' });
    }, [entries, approvals.length]);

    async function takeTurn(path: string, body: unknown, initial: Entry[]): Promise<boolean> {
        setError('');
        setLive(initial);

        let sent = false;

        try {
            await streamTurn(`/nanos/${nano.id}/${path}`, body, (event) => {
                sent = true;

                if (event.type === 'error') {
                    setError(event.data.message);
                } else {
                    setLive((current) => applyEvent(current ?? [], event));
                }
            });
        } catch (reason) {
            setError(reason instanceof Error ? reason.message : 'The connection dropped.');
        }

        router.reload({ only: ['nano', 'entries', 'approvals', 'busy'], onFinish: () => setLive(null) });

        return sent;
    }

    async function send(event?: FormEvent) {
        event?.preventDefault();

        const text = message.trim();

        if (!text || busy || approvals.length > 0) {
            return;
        }

        setMessage('');

        if (!(await takeTurn('messages', { message: text }, [...entries, { kind: 'said', by: 'user', text }]))) {
            setMessage(text);
        }
    }

    function answer(approve: boolean) {
        void takeTurn('approvals', { calls: approvals.map(({ id }) => id), approve }, entries);
    }

    function sendOnEnter(event: KeyboardEvent) {
        if (event.key === 'Enter' && !event.shiftKey && !event.nativeEvent.isComposing) {
            event.preventDefault();
            void send();
        }
    }

    return (
        <div className="mx-auto grid max-w-6xl gap-x-12 px-5 lg:grid-cols-[1fr_18rem]">
            <Head title={nano.name} />
            <main className="flex min-h-screen min-w-0 flex-col">
                <header className="sticky top-0 z-10 flex items-center gap-4 border-b border-line bg-paper py-4">
                    <Glyph seed={nano.id} busy={busy} />
                    <div className="min-w-0 flex-1">
                        <h1 className="truncate text-xl font-semibold tracking-tight">{nano.name}</h1>
                        <p className="text-sm text-muted" role="status">
                            {approvals.length > 0 ? 'Waiting for you' : busy ? 'Working' : 'Ready'}
                        </p>
                    </div>
                    <Link href="/" className="text-muted hover:text-ink">
                        Your crew
                    </Link>
                </header>

                <div className="flex-1 space-y-6 py-8">
                    {entries.length === 0 && (
                        <p className="text-muted">Say hello, or give {nano.name} something to do.</p>
                    )}
                    {entries.map((entry, index) =>
                        entry.kind === 'said' ? (
                            <Speech key={index} entry={entry} />
                        ) : (
                            <CommandBlock
                                key={index}
                                entry={entry}
                                waiting={approvals.some(({ id }) => id === entry.id)}
                            />
                        ),
                    )}
                    {approvals.length > 0 && (
                        <div className="space-y-3">
                            <p className="font-medium">
                                {approvals.length === 1
                                    ? 'Run this command?'
                                    : `Run these ${approvals.length} commands?`}
                            </p>
                            <div className="flex gap-3">
                                <button type="button" onClick={() => answer(true)} className={buttonClass}>
                                    Run
                                </button>
                                <button type="button" onClick={() => answer(false)} className={quietButtonClass}>
                                    Don’t run
                                </button>
                            </div>
                        </div>
                    )}
                    {error && (
                        <p role="alert" className="text-rust">
                            {error}
                        </p>
                    )}
                    <div ref={end} className="scroll-mb-40" />
                </div>

                <form onSubmit={send} className="sticky bottom-0 flex items-end gap-3 bg-paper py-4">
                    <textarea
                        aria-label={`Message ${nano.name}`}
                        placeholder={approvals.length > 0 ? 'Answer the request above first' : `Message ${nano.name}`}
                        value={message}
                        rows={2}
                        maxLength={20000}
                        disabled={approvals.length > 0}
                        onChange={(event) => setMessage(event.target.value)}
                        onKeyDown={sendOnEnter}
                        className={`${inputClass} resize-none`}
                    />
                    <button
                        type="submit"
                        disabled={busy || approvals.length > 0 || !message.trim()}
                        className={buttonClass}
                    >
                        Send
                    </button>
                </form>
            </main>
            <aside aria-label="Settings" className="border-t border-line py-8 lg:border-t-0 lg:py-6">
                <NanoSettings key={nano.memory} nano={nano} busy={busy} />
            </aside>
        </div>
    );
}

function Speech({ entry }: { entry: Said }) {
    return entry.by === 'user' ? (
        <p className="ml-auto w-fit max-w-[85%] rounded-lg bg-mint px-4 py-2.5 break-words whitespace-pre-wrap">
            {entry.text}
        </p>
    ) : (
        <p className="max-w-prose leading-relaxed break-words whitespace-pre-wrap">{entry.text}</p>
    );
}

function applyEvent(entries: Entry[], event: TurnEvent): Entry[] {
    const last = entries.at(-1);

    switch (event.type) {
        case 'text':
            return last?.kind === 'said' && last.by === 'assistant'
                ? [...entries.slice(0, -1), { ...last, text: last.text + event.data.delta }]
                : [...entries, { kind: 'said', by: 'assistant', text: event.data.delta }];
        case 'tool_call':
            return [
                ...entries,
                {
                    kind: 'used',
                    id: event.data.id,
                    tool: event.data.name,
                    arguments: event.data.arguments,
                    output: null,
                    failed: false,
                    denied: false,
                },
            ];
        case 'tool_result':
            return entries.map((entry) =>
                entry.kind === 'used' && entry.id === event.data.id
                    ? { ...entry, output: event.data.output, failed: event.data.failed, denied: event.data.denied }
                    : entry,
            );
        default:
            return entries;
    }
}
