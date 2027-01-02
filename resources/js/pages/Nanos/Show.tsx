import { Head, router } from '@inertiajs/react';
import { useState } from 'react';

import ArtifactPanel from '@/components/artifacts/ArtifactPanel';
import BesideChat from '@/components/chat/BesideChat';
import type { Beside } from '@/components/chat/BesideChat';
import Chat from '@/components/chat/Chat';
import SidePanel from '@/components/SidePanel';
import type { ArtifactData } from '@/lib/artifact-data';
import type { ArtifactComments } from '@/lib/comments';
import type { ArtifactProblems } from '@/lib/artifact-problems';
import type { Opened } from '@/lib/artifacts';
import { useBeside } from '@/lib/use-beside';
import { useListProps } from '@/lib/feed';
import type { ListedPage } from '@/lib/pages';
import type { ListView } from '@/lib/records';
import { chatPath, pageTitle } from '@/lib/side-chats';
import type { Chat as ChatData, Nano, OpenedSideChat, Service } from '@/lib/types';
import { useWarm } from '@/lib/warm';
import { useWatching } from '@/lib/watching';
import { PANELS } from '@/panels';

/** How many records each one has, for the panel with the artifacts. */
const LISTS = ['lists'];

const PANEL_CODE = PANELS.map(({ Content }) => Content.load);

interface Props extends Beside {
    nano: Nano;
    chat: ChatData;
    /** The other chat it is, or null for the nano's main one. */
    sideChat: OpenedSideChat | null;
    services: Service[];
    pages: ListedPage[];
    /** The one that the address says is open. */
    artifact: Opened | null;
    /** What's in the lists on it, by block. */
    views: ListView[];
    /** What it remembers, if it's HTML. */
    artifactData: ArtifactData | null;
    /** What went wrong in it, if it's HTML. */
    artifactProblems: ArtifactProblems | null;
    artifactComments: ArtifactComments | null;
}

export default function Show(props: Props) {
    const {
        nano,
        chat,
        sideChat,
        services,
        pages,
        artifact,
        views,
        artifactData,
        artifactProblems,
    } = props;
    const { artifactComments } = props;
    const { subagent, openedCoding, openedFile, pull } = props;
    const [openPanel, setOpenPanel] = useState<string | null>(null);
    const [openedFirst] = useState(() =>
        new URLSearchParams(window.location.search).get('artifact'),
    );
    const address = chatPath(nano, sideChat);
    useWatching(address);
    useListProps(LISTS);
    useWarm(PANEL_CODE);
    const closeBeside = useBeside(Boolean(subagent ?? openedCoding ?? openedFile ?? pull));
    // Someone may delete it while it's open...
    const opened = artifact && pages.some(({ id }) => id === artifact.page.id) ? artifact : null;
    // There's one at a time...
    const panel =
        opened || subagent || openedCoding || openedFile || pull
            ? undefined
            : PANELS.find(({ id }) => id === openPanel);

    /** Back to the chat, or to the list it was opened from. */
    function closeArtifact() {
        router.get(
            address,
            {},
            {
                only: ['artifact', 'views', 'artifactData', 'artifactProblems', 'artifactComments'],
                preserveState: true,
                preserveScroll: true,
            },
        );
    }

    function open(id: string | null) {
        closeBeside();
        setOpenPanel(id);

        if (opened) {
            closeArtifact();
        }
    }

    return (
        <div className="flex h-full">
            <Head title={pageTitle(nano, sideChat)} />
            <Chat
                key={address}
                nano={nano}
                chat={chat}
                sideChat={sideChat}
                services={services}
                // The button of what's open opens the list again...
                openPanel={opened ? 'artifact' : (panel?.id ?? null)}
                onOpenPanel={open}
            />
            {opened && (
                <ArtifactPanel
                    key={opened.page.id}
                    nano={nano}
                    artifact={opened}
                    views={views}
                    artifactData={artifactData}
                    problems={artifactProblems}
                    comments={artifactComments}
                    wasOpen={String(opened.page.id) === openedFirst}
                    onClose={closeArtifact}
                />
            )}
            <BesideChat
                subagent={subagent}
                openedCoding={openedCoding}
                openedFile={openedFile}
                pull={pull}
                nano={nano}
                services={services}
                onClose={closeBeside}
            />
            {panel && (
                <SidePanel key={panel.id} label={panel.label} onClose={() => setOpenPanel(null)}>
                    <panel.Content key={nano.id} nano={nano} />
                </SidePanel>
            )}
        </div>
    );
}
