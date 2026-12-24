import { Head, router, usePage } from '@inertiajs/react';
import { FileIcon } from 'lucide-react';
import { useEffect, useState } from 'react';
import type { ReactNode } from 'react';

import Glyph from '@/components/Glyph';
import GroupFace from '@/components/groups/GroupFace';
import PageHeader from '@/components/PageHeader';
import { fileSize } from '@/lib/files';
import { fill, takeShared } from '@/lib/share';
import type { Shared } from '@/lib/share';
import type { SharedProps } from '@/lib/types';

/** Where someone lands who shared something with the installed app. It only fills in a message. */
export default function Share() {
    const { crew, groups } = usePage<SharedProps>().props;
    const [shared, setShared] = useState<Shared | null>();

    useEffect(() => {
        void takeShared().then((taken) => setShared(taken ?? null));
    }, []);

    async function choose(chat: string, content: Shared) {
        await fill(chat, content);
        router.visit(chat, { replace: true });
    }

    return (
        <div className="flex h-full flex-col">
            <Head title="Share with a nano" />
            <PageHeader>
                <h1 className="text-heading3 font-medium">Share with a nano</h1>
            </PageHeader>
            <div className="min-h-0 flex-1 overflow-y-auto p-5 md:p-8">
                {shared === null && (
                    <p className="text-body text-muted-foreground">
                        There’s nothing here any more. Share it again from the other app.
                    </p>
                )}
                {shared && (
                    <div className="mx-auto max-w-lg space-y-5">
                        <Content {...shared} />
                        <p className="text-body text-muted-foreground">
                            Choose a chat. Nothing is sent until you press Send there.
                        </p>
                        <ul className="space-y-0.5">
                            {crew.map((nano) => (
                                <Row
                                    key={nano.id}
                                    face={
                                        <Glyph
                                            seed={nano.glyph}
                                            color={nano.color}
                                            className="size-8"
                                        />
                                    }
                                    name={nano.name}
                                    onClick={() => void choose(`/nanos/${nano.id}`, shared)}
                                />
                            ))}
                            {/* A group takes no files... */}
                            {shared.files.length === 0 &&
                                groups.map((group) => (
                                    <Row
                                        key={`group-${group.id}`}
                                        face={<GroupFace members={group.members} />}
                                        name={group.name}
                                        onClick={() => void choose(`/groups/${group.id}`, shared)}
                                    />
                                ))}
                        </ul>
                    </div>
                )}
            </div>
        </div>
    );
}

function Content({ text, files }: Shared) {
    return (
        <div className="space-y-2 rounded-xl border p-3 text-body">
            {text && (
                <p className="max-h-52 overflow-y-auto wrap-anywhere whitespace-pre-wrap">{text}</p>
            )}
            {files.map((file) => (
                <p key={`${file.name}-${file.size}`} className="flex items-center gap-2">
                    <FileIcon className="size-4 shrink-0 text-muted-foreground" />
                    <span className="min-w-0 truncate">{file.name}</span>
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
