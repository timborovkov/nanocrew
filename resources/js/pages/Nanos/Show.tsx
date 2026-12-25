import { Head } from '@inertiajs/react';
import { useState } from 'react';

import Chat from '@/components/chat/Chat';
import SubagentPanel from '@/components/chat/SubagentPanel';
import SidePanel from '@/components/SidePanel';
import { useListProps } from '@/lib/feed';
import { useSubagent } from '@/lib/subagent-panel';
import type { Chat as ChatData, Nano, OpenedSubagent, Service } from '@/lib/types';
import { useWatching } from '@/lib/watching';
import { PANELS } from '@/panels';

/** How many records each one has, for the panel with the pages. */
const LISTS = ['lists'];

export default function Show({
    nano,
    chat,
    services,
    subagent,
}: {
    nano: Nano;
    chat: ChatData;
    services: Service[];
    /** The one that's open beside the chat. */
    subagent: OpenedSubagent | null;
}) {
    const [openPanel, setOpenPanel] = useState<string | null>(null);
    useWatching(`/nanos/${nano.id}`);
    useListProps(LISTS);
    const closeSubagent = useSubagent(subagent);
    const panel = subagent ? undefined : PANELS.find(({ id }) => id === openPanel);

    function open(id: string | null) {
        closeSubagent();
        setOpenPanel(id);
    }

    return (
        <div className="flex h-full">
            <Head title={nano.name} />
            <Chat
                key={nano.id}
                nano={nano}
                chat={chat}
                services={services}
                openPanel={panel?.id ?? null}
                onOpenPanel={open}
            />
            {subagent && (
                <SubagentPanel
                    key={subagent.id}
                    subagent={subagent}
                    nano={nano}
                    services={services}
                    onClose={closeSubagent}
                />
            )}
            {panel && (
                <SidePanel key={panel.id} label={panel.label} onClose={() => setOpenPanel(null)}>
                    <panel.Content key={nano.id} nano={nano} />
                </SidePanel>
            )}
        </div>
    );
}
