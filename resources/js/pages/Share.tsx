import { Head, router, usePage } from '@inertiajs/react';
import { FileIcon, XIcon } from 'lucide-react';
import { useEffect, useState } from 'react';
import type { ReactNode } from 'react';

import Glyph from '@/components/Glyph';
import GroupFace from '@/components/groups/GroupFace';
import PageHeader from '@/components/PageHeader';
import { Button } from '@/components/ui/button';
import { Spinner } from '@/components/ui/spinner';
import { choose, fileSize } from '@/lib/files';
import { reveal } from '@/lib/reveal';
import { chooseAgain, chooseChat, drop, lookForShares, remove, useSharing } from '@/lib/share';
import type { Share, Shared } from '@/lib/share';
import type { SharedProps } from '@/lib/types';

/** Where someone lands who shared something with the installed app. It only fills in a message. */
export default function ShareWithNano() {
    const { shares, isOpening, isLooking } = useSharing();
    const [name, setName] = useState('');
    const [problem, setProblem] = useState<string>();

    useEffect(() => void lookForShares(), []);

    function open(chat: string, chosen: string, ids: string[]) {
        // A second tap finds nothing left to give...
        if (!chooseChat(chat, ids)) {
            return;
        }

        const failed = () => {
            chooseAgain();
            setProblem(`The chat with ${chosen} didn’t open. Choose one again.`);
        };

        setName(chosen);
        setProblem(undefined);
        router.visit(chat, {
            replace: true,
            // Someone may end up elsewhere, such as when the nano is gone...
            onSuccess: ({ url }) => url.split('?')[0] === chat || failed(),
            onCancel: failed,
            onHttpException: failed,
            onNetworkError: failed,
        });
    }

    return (
        <div className="flex h-full flex-col">
            <Head title="Share with a nano" />
            <PageHeader>
                <h1 className="text-heading3 font-medium">Share with a nano</h1>
            </PageHeader>
            <div className="min-h-0 flex-1 overflow-y-auto p-5 md:p-8">
                <div className="mx-auto max-w-lg space-y-5 text-body">
                    {problem && <p role="alert">{problem}</p>}
                    {isOpening ? (
                        <p role="status" className="flex items-center gap-2 text-muted-foreground">
                            <Spinner aria-hidden /> Opening {name}…
                        </p>
                    ) : shares.length > 0 ? (
                        <Chats shares={shares} onPick={open} />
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

interface ChatsProps {
    shares: Share[];
    onPick: (chat: string, name: string, ids: string[]) => void;
}

function Chats({ shares, onPick }: ChatsProps) {
    const { crew, groups, space, spaces } = usePage<SharedProps>().props;
    const shown = shares.filter(({ text, files }) => text !== '' || files.length > 0);
    const ids = shares.map(({ id }) => id);
    const files = shown.flatMap((share) => share.files);
    const isLeftOut = shown.length < shares.length && shares.some((share) => share.isLeftOut);
    const { problem } = choose(files, 0);
    // A group takes no files...
    const open = files.length === 0 ? groups : [];

    if (shown.length === 0) {
        return (
            <>
                <p role="alert">
                    {isLeftOut
                        ? 'That’s too much to share at once. Each file can be up to 10 MB.'
                        : 'There was nothing in what you shared.'}
                </p>
                <Drop>Close</Drop>
            </>
        );
    }

    return (
        <>
            {shown.length > 1 && (
                <p>These are {shown.length} separate shares. All of them go in your message.</p>
            )}
            {shown.map((share) => (
                <Content
                    key={share.id}
                    {...share}
                    onRemove={shown.length > 1 ? () => remove(share.id) : undefined}
                />
            ))}
            {isLeftOut && (
                <p role="alert">
                    What you shared last was too much together with this, so it isn’t here. Choose a
                    chat for this or remove it first, then share it again.
                </p>
            )}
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
                        onClick={() => onPick(`/nanos/${id}`, name, ids)}
                    />
                ))}
                {open.map(({ id, name, members }) => (
                    <Row
                        key={`group-${id}`}
                        face={<GroupFace members={members} />}
                        name={name}
                        onClick={() => onPick(`/groups/${id}`, name, ids)}
                    />
                ))}
            </ul>
            <Drop>Don’t share it</Drop>
        </>
    );
}

function Drop({ children }: { children: string }) {
    return (
        <Button
            variant="ghost"
            onClick={() => {
                drop();
                router.visit('/');
            }}
        >
            {children}
        </Button>
    );
}

interface ContentProps extends Shared {
    onRemove?: () => void;
}

function Content({ text, files, onRemove }: ContentProps) {
    return (
        <div className="flex gap-2 rounded-xl border p-3 text-body">
            <div className="min-w-0 flex-1 space-y-2">
                {text && (
                    <p className="max-h-52 overflow-y-auto wrap-anywhere whitespace-pre-wrap">
                        {reveal(text)}
                    </p>
                )}
                {files.map((file) => (
                    <p key={`${file.name}-${file.size}`} className="flex items-center gap-2">
                        <FileIcon className="size-4 shrink-0 text-muted-foreground" />
                        <span className="min-w-0 truncate">{reveal(file.name)}</span>
                        <span className="shrink-0 text-muted-foreground">
                            {fileSize(file.size)}
                        </span>
                    </p>
                ))}
            </div>
            {onRemove && (
                <Button
                    variant="ghost"
                    size="icon-sm"
                    className="-my-1 -mr-1"
                    aria-label="Remove this one"
                    onClick={onRemove}
                >
                    <XIcon />
                </Button>
            )}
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
