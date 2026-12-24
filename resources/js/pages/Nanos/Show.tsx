import { Head, router } from '@inertiajs/react';
import { useState } from 'react';

import ArtifactPanel from '@/components/artifacts/ArtifactPanel';
import Chat from '@/components/chat/Chat';
import SidePanel from '@/components/SidePanel';
import type { Opened } from '@/lib/artifacts';
import { useListProps } from '@/lib/feed';
import type { ListedPage } from '@/lib/pages';
import type { ListView } from '@/lib/records';
import type { Chat as ChatData, Nano, Service } from '@/lib/types';
import { useWatching } from '@/lib/watching';
import { PANELS } from '@/panels';

/** How many records each one has, for the panel with the artifacts. */
const LISTS = ['lists'];

interface Props {
    nano: Nano;
    chat: ChatData;
    services: Service[];
    pages: ListedPage[];
    /** The one that the address says is open. */
    artifact: Opened | null;
    /** What's in the lists on it, by block. */
    views: ListView[];
}

export default function Show({ nano, chat, services, pages, artifact, views }: Props) {
    const [openPanel, setOpenPanel] = useState<string | null>(null);
    const [openedFirst] = useState(() =>
        new URLSearchParams(window.location.search).get('artifact'),
    );
    useWatching(`/nanos/${nano.id}`);
    useListProps(LISTS);
    const panel = PANELS.find(({ id }) => id === openPanel);
    // Someone may delete it while it's open...
    const opened = artifact && pages.some(({ id }) => id === artifact.page.id) ? artifact : null;

    /** Back to the chat, or to the list it was opened from. */
    function closeArtifact() {
        router.get(
            `/nanos/${nano.id}`,
            {},
            { only: ['artifact', 'views'], preserveState: true, preserveScroll: true },
        );
    }

    function open(id: string | null) {
        setOpenPanel(id);

        if (opened) {
            closeArtifact();
        }
    }

    return (
        <div className="flex h-full">
            <Head title={nano.name} />
            <Chat
                key={nano.id}
                nano={nano}
                chat={chat}
                services={services}
                // There's one at a time, so its button opens the list again...
                openPanel={opened ? 'artifact' : openPanel}
                onOpenPanel={open}
            />
            {opened ? (
                <ArtifactPanel
                    key={opened.page.id}
                    nano={nano}
                    artifact={opened}
                    views={views}
                    wasOpen={String(opened.page.id) === openedFirst}
                    onClose={closeArtifact}
                />
            ) : (
                panel && (
                    <SidePanel
                        key={panel.id}
                        label={panel.label}
                        onClose={() => setOpenPanel(null)}
                    >
                        <panel.Content key={nano.id} nano={nano} />
                    </SidePanel>
                )
            )}
        </div>
    );
}
