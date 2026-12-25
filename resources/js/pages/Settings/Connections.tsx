import { Head, Link, usePage } from '@inertiajs/react';
import { ChevronRightIcon } from 'lucide-react';
import { useState } from 'react';

import AppList from '@/components/connections/AppList';
import AppLogo from '@/components/connections/AppLogo';
import RegisteredApps from '@/components/connections/RegisteredApps';
import ServerForm from '@/components/connections/ServerForm';
import Problem from '@/components/Problem';
import { appOf, askedFor, firstChoice, toolCount } from '@/lib/connections';
import type { App, Found, Preset } from '@/lib/connections';
import { registrarOf } from '@/lib/registrars';
import type { RegisteredApp, Registrar } from '@/lib/registrars';
import type { Pickable, Server, SharedProps } from '@/lib/types';

interface Props {
    servers: Server[];
    /** Everyone to choose from, in any of the spaces. */
    nanos: Pickable[];
    apps: App[];
    /** What a search in the public list found, once there was one. */
    found?: Found;
    redirectAddress: string;
    registrars: Registrar[];
    registeredApps: RegisteredApp[];
    isAlone: boolean;
}

export default function Connections(props: Props) {
    const { servers, nanos, apps, found, redirectAddress } = props;
    const { registrars, registeredApps, isAlone } = props;
    const { flash, url } = usePage<SharedProps>();
    const [adding, setAdding] = useState<Preset | null>(() => askedFor(apps, url));
    // Kept, because the page reads its props again soon after it opens, and these are gone then...
    const [{ problem, nano_ids: picked }] = useState(flash);

    return (
        <section aria-labelledby="connections">
            <Head title="Connections" />
            <h2 id="connections" className="mb-1 text-heading3 font-medium">
                Connections
            </h2>
            <p className="mb-4 text-body text-muted-foreground">
                Give your nanos tools from other services. Only connect ones you trust: they see
                what your nanos send them. In a shared space, only you see what they return, but
                everyone reads what a nano writes from it.
            </p>
            {typeof problem === 'string' && <Problem text={problem} className="mb-4" />}
            {!adding && servers.length > 0 && (
                <ul className="mb-10 space-y-3">
                    {servers.map((server) => (
                        <ServerRow key={server.id} server={server} app={appOf(server, apps)} />
                    ))}
                </ul>
            )}
            {adding ? (
                <ServerForm
                    preset={adding}
                    registrar={registrarOf(adding.app, registrars)}
                    isAlone={isAlone}
                    redirectAddress={redirectAddress}
                    access={firstChoice(nanos, url, picked)}
                    onClose={() => setAdding(null)}
                />
            ) : (
                <AppList
                    apps={apps}
                    servers={servers}
                    registrars={registrars}
                    found={found}
                    onPick={setAdding}
                />
            )}
            {!adding && registeredApps.length > 0 && (
                <RegisteredApps apps={registeredApps} isAlone={isAlone} />
            )}
        </section>
    );
}

function ServerRow({ server, app }: { server: Server; app?: App }) {
    const { id, name, host, tools, problem, to_review } = server;

    return (
        <li>
            <Link
                href={`/settings/connections/${id}`}
                className="flex items-center gap-3 rounded-xl border p-3 outline-none transition-colors hover:bg-accent focus-visible:border-ring focus-visible:ring-3 focus-visible:ring-ring/50"
            >
                <AppLogo app={app?.id} name={name} className="size-10" />
                <span className="min-w-0 flex-1">
                    <span className="block truncate text-body font-medium">{name}</span>
                    <span className="block truncate text-body-sm text-muted-foreground">
                        {host}, {toolCount(tools)}
                    </span>
                    {problem && (
                        <span className="block text-body-sm text-destructive">{problem}</span>
                    )}
                    {to_review > 0 && (
                        <span className="block text-body-sm">
                            {toolCount(to_review)} new or changed
                        </span>
                    )}
                </span>
                <ChevronRightIcon className="size-4 shrink-0 text-muted-foreground" />
            </Link>
        </li>
    );
}
