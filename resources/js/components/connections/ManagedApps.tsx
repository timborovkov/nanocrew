import { usePage } from '@inertiajs/react';
import { ArrowLeftIcon } from 'lucide-react';
import type { FormEvent } from 'react';

import AppLogo from '@/components/connections/AppLogo';
import ComposioNotice from '@/components/connections/ComposioNotice';
import ComposioSetting from '@/components/connections/ComposioSetting';
import ServerRow from '@/components/connections/ServerRow';
import Problem from '@/components/Problem';
import { Button } from '@/components/ui/button';
import { Input } from '@/components/ui/input';
import type { ManagedSearch } from '@/lib/use-managed-search';
import type { Composio, ManagedApp, ManagedFound, ManagedPick } from '@/lib/composio';
import { toolCount } from '@/lib/connections';
import { reveal } from '@/lib/reveal';
import type { Server, SharedProps } from '@/lib/types';

interface Props {
    composio: Composio;
    /** What this person connected through it. */
    connected: Server[];
    /** What Composio has, once someone asked. */
    found?: ManagedFound;
    search: ManagedSearch;
    onPick: (pick: ManagedPick) => void;
    onClose: () => void;
}

/** The apps someone can connect through Composio, and what whoever runs the server can change about it. */
export default function ManagedApps(props: Props) {
    const { composio, connected, search, onClose } = props;
    const { runsInstall } = usePage<SharedProps>().props;

    return (
        <section aria-labelledby="composio" className="space-y-3">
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
            <p className="text-body-sm">
                {composio.on
                    ? 'Hundreds of apps, each with a click and a sign-in.'
                    : 'Off. With a key from Composio, connecting hundreds more apps only takes a click and a sign-in, and nobody has to register one.'}
            </p>
            <ComposioNotice />
            {connected.length > 0 && (
                <div className="space-y-3 py-3">
                    <h4 className="text-body font-medium">Your connected apps</h4>
                    <ul className="space-y-3">
                        {connected.map((server) => (
                            <ServerRow key={server.id} server={server} />
                        ))}
                    </ul>
                </div>
            )}
            {composio.on && <Finder {...props} />}
            {runsInstall && (
                <ComposioSetting composio={composio} onTurnedOn={() => search.look('')} />
            )}
        </section>
    );
}

/** Any app that Composio has a sign-in for, to connect one more. */
function Finder({ connected, found, search, onPick }: Props) {
    const { words, setWords, searching, popular, look } = search;

    function submit(event: FormEvent) {
        event.preventDefault();
        look(words);
    }

    return (
        <div className="space-y-3">
            <h4 className="text-body font-medium">Connect an app</h4>
            <form onSubmit={submit} className="flex gap-2">
                <Input
                    type="search"
                    aria-label="Search Composio’s apps"
                    placeholder="Search all of Composio’s apps"
                    maxLength={100}
                    value={words}
                    onChange={(event) => setWords(event.target.value)}
                />
                <Button type="submit" variant="outline" disabled={searching}>
                    {searching ? 'Searching' : 'Search'}
                </Button>
            </form>
            <div aria-live="polite" className="space-y-3">
                {!searching && found?.kind === 'apps' && popular && (
                    <p className="text-body-sm text-muted-foreground">
                        Popular at Composio. Search to find any other.
                    </p>
                )}
                {!searching && found && (
                    <Results connected={connected} found={found} onPick={onPick} />
                )}
            </div>
        </div>
    );
}

interface ResultsProps {
    connected: Server[];
    found: NonNullable<ManagedFound>;
    onPick: (pick: ManagedPick) => void;
}

function Results({ connected, found, onPick }: ResultsProps) {
    if (found.kind === 'problem') {
        return <Problem text={found.problem} />;
    }

    if (found.apps.length === 0) {
        return (
            <p className="text-body text-muted-foreground">
                Composio has no app like that which you can just sign in to.
            </p>
        );
    }

    return (
        <ul className="divide-y overflow-hidden rounded-xl border">
            {found.apps.map((app) => (
                <Row
                    key={app.id}
                    app={app}
                    isConnected={connected.some((server) => server.managed_app === app.id)}
                    onPick={() => onPick(app)}
                />
            ))}
        </ul>
    );
}

interface RowProps {
    app: ManagedApp;
    /** Another account of the same app can still be connected. */
    isConnected: boolean;
    onPick: () => void;
}

function Row({ app, isConnected, onPick }: RowProps) {
    const name = reveal(app.name);

    return (
        <li className="flex items-center gap-3 p-3">
            <AppLogo app={app.id} name={name} className="size-10" />
            <div className="min-w-0 flex-1 wrap-anywhere">
                <p className="text-body font-medium">{name}</p>
                <p className="line-clamp-2 text-body-sm text-muted-foreground">
                    {reveal(app.about) || toolCount(app.tools)}
                </p>
            </div>
            <Button
                variant="outline"
                size="sm"
                aria-label={isConnected ? `Add another account of ${name}` : `Connect ${name}`}
                onClick={onPick}
            >
                {isConnected ? 'Add another' : 'Connect'}
            </Button>
        </li>
    );
}
