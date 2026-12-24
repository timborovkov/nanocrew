import { Head, router, usePage } from '@inertiajs/react';
import { FileIcon } from 'lucide-react';
import { useEffect, useState } from 'react';
import type { ReactNode } from 'react';

import Glyph from '@/components/Glyph';
import GroupFace from '@/components/groups/GroupFace';
import PageHeader from '@/components/PageHeader';
import { Button } from '@/components/ui/button';
import { Spinner } from '@/components/ui/spinner';
import { choose, fileSize } from '@/lib/files';
import { reveal } from '@/lib/reveal';
import { claim, fill, readShared, receive, takeShared, useShared } from '@/lib/share';
import type { Shared } from '@/lib/share';
import type { SharedProps } from '@/lib/types';

/** The chat someone chose. */
interface Chosen {
    chat: string;
    name: string;
    isOpening: boolean;
}

/** Where someone lands who shared something with the installed app. It only fills in a message. */
export default function Share() {
    const shared = useShared();
    const [isLooking, setLooking] = useState(() => !readShared());
    const [chosen, setChosen] = useState<Chosen>();

    useEffect(() => {
        if (!readShared()) {
            void takeShared(navigator.serviceWorker?.controller)
                .then((taken) => taken && receive(taken))
                .finally(() => setLooking(false));
        }
    }, []);

    function open(chat: string, name: string) {
        setChosen({ chat, name, isOpening: true });
        router.visit(chat, {
            replace: true,
            onFinish: () => setChosen({ chat, name, isOpening: false }),
        });
    }

    function pickChat(chat: string, name: string) {
        const content = claim();

        if (content) {
            fill(chat, content);
            open(chat, name);
        }
    }

    return (
        <div className="flex h-full flex-col">
            <Head title="Share with a nano" />
            <PageHeader>
                <h1 className="text-heading3 font-medium">Share with a nano</h1>
            </PageHeader>
            <div className="min-h-0 flex-1 overflow-y-auto p-5 md:p-8">
                <div className="mx-auto max-w-lg space-y-5 text-body">
                    {shared ? (
                        <Chats shared={shared} onPick={pickChat} />
                    ) : chosen ? (
                        <Opening {...chosen} onOpen={() => open(chosen.chat, chosen.name)} />
                    ) : isLooking ? (
                        <Spinner aria-label="Loading" />
                    ) : (
                        <p className="text-muted-foreground">
                            There’s nothing here any more. Share it again from the other app.
                        </p>
                    )}
                </div>
            </div>
        </div>
    );
}

function Opening({ name, isOpening, onOpen }: Chosen & { onOpen: () => void }) {
    return isOpening ? (
        <p role="status" className="flex items-center gap-2 text-muted-foreground">
            <Spinner aria-hidden /> Opening {name}…
        </p>
    ) : (
        <>
            <p role="alert">It’s in your message to {name}, but the chat didn’t open.</p>
            <Button variant="secondary" onClick={onOpen}>
                Try again
            </Button>
        </>
    );
}

interface ChatsProps {
    shared: Shared;
    onPick: (chat: string, name: string) => void;
}

function Chats({ shared, onPick }: ChatsProps) {
    const { crew, groups, space, spaces } = usePage<SharedProps>().props;
    const { problem } = choose(shared.files, 0);
    // A group takes no files...
    const open = shared.files.length === 0 ? groups : [];

    return (
        <>
            <Content {...shared} />
            {problem && <p role="alert">{problem} The rest is left out.</p>}
            <p className="text-muted-foreground">
                {crew.length + open.length === 0
                    ? `There’s no nano in ${space.name} yet.`
                    : 'Choose a chat. Nothing is sent until you press Send there.'}
                {spaces.length > 1 &&
                    ' For another space, open that first. What you shared waits for you.'}
            </p>
            <ul className="space-y-0.5">
                {crew.map(({ id, name, glyph, color }) => (
                    <Row
                        key={id}
                        face={<Glyph seed={glyph} color={color} className="size-8" />}
                        name={name}
                        onClick={() => onPick(`/nanos/${id}`, name)}
                    />
                ))}
                {open.map(({ id, name, members }) => (
                    <Row
                        key={`group-${id}`}
                        face={<GroupFace members={members} />}
                        name={name}
                        onClick={() => onPick(`/groups/${id}`, name)}
                    />
                ))}
            </ul>
            <Button
                variant="ghost"
                onClick={() => {
                    claim();
                    router.visit('/');
                }}
            >
                Don’t share it
            </Button>
        </>
    );
}

function Content({ text, files }: Shared) {
    return (
        <div className="space-y-2 rounded-xl border p-3 text-body">
            {text && (
                <p className="max-h-52 overflow-y-auto wrap-anywhere whitespace-pre-wrap">
                    {reveal(text)}
                </p>
            )}
            {files.map((file) => (
                <p key={`${file.name}-${file.size}`} className="flex items-center gap-2">
                    <FileIcon className="size-4 shrink-0 text-muted-foreground" />
                    <span className="min-w-0 truncate">{reveal(file.name)}</span>
                    <span className="shrink-0 text-muted-foreground">{fileSize(file.size)}</span>
                </p>
            ))}
        </div>
    );
}

function Row({ face, name, onClick }: { face: ReactNode; name: string; onClick: () => void }) {
    return (
        <li>
            <button
                type="button"
                onClick={onClick}
                className="flex w-full items-center gap-3 rounded-lg px-2.5 py-2 text-left text-body font-medium outline-none hover:bg-accent focus-visible:ring-2 focus-visible:ring-ring"
            >
                {face}
                <span className="truncate">{name}</span>
            </button>
        </li>
    );
}
