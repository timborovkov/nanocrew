import { usePage } from '@inertiajs/react';
import { ArrowLeftIcon } from 'lucide-react';

import AppLogo from '@/components/connections/AppLogo';
import ComposioNotice from '@/components/connections/ComposioNotice';
import ComposioSetting from '@/components/connections/ComposioSetting';
import ManagedLibrary from '@/components/connections/ManagedLibrary';
import ServerRow from '@/components/connections/ServerRow';
import { Button } from '@/components/ui/button';
import type { Composio, ManagedLibrary as Library, ManagedPick } from '@/lib/composio';
import type { Server, SharedProps } from '@/lib/types';

interface Props {
    composio: Composio;
    /** What this person connected through it. */
    connected: Server[];
    /** What Composio has, once it was asked. */
    library?: Library;
    /** What they're looking for. */
    search: string;
    onSearch: (words: string) => void;
    onPick: (pick: ManagedPick) => void;
    onClose: () => void;
}

/** The apps someone can connect through Composio, and what whoever runs the server can change about it. */
export default function ManagedApps(props: Props) {
    const { composio, connected, library, search, onSearch, onPick, onClose } = props;
    const { runsInstall } = usePage<SharedProps>().props;

    return (
        <section aria-labelledby="composio" className="space-y-8">
            <div className="space-y-3">
                <Button variant="ghost" className="-ml-2.5" onClick={onClose}>
                    <ArrowLeftIcon />
                    All apps
                </Button>
                <div className="flex items-center gap-3">
                    <AppLogo app="composio" name="Composio" className="size-10" />
                    <h3 id="composio" className="text-body-lg font-medium">
                        Apps through Composio
                    </h3>
                </div>
                <ol className="list-decimal space-y-1 pl-5 text-body">
                    {!composio.on && <li>Turn Composio on with a key. You only do this once.</li>}
                    <li>Pick an app below. There are hundreds.</li>
                    <li>Sign in with your account for that app.</li>
                    <li>That’s it. Ask a nano to do something with it.</li>
                </ol>
                <ComposioNotice />
            </div>
            {!composio.on && runsInstall && <ComposioSetting composio={composio} />}
            {connected.length > 0 && (
                <section aria-labelledby="managed" className="space-y-3">
                    <h4 id="managed" className="text-body font-medium">
                        Your connected apps
                    </h4>
                    <ul className="space-y-3">
                        {connected.map((server) => (
                            <ServerRow key={server.id} server={server} />
                        ))}
                    </ul>
                </section>
            )}
            {composio.on && (
                <ManagedLibrary
                    library={library}
                    connected={connected}
                    search={search}
                    onSearch={onSearch}
                    onPick={onPick}
                />
            )}
            {composio.on && runsInstall && (
                <section aria-labelledby="managed-setting" className="space-y-3">
                    <h4 id="managed-setting" className="text-body font-medium">
                        Composio on this server
                    </h4>
                    <ComposioSetting composio={composio} />
                </section>
            )}
        </section>
    );
}
