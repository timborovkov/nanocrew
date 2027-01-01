import { Head, usePage } from '@inertiajs/react';
import { useState } from 'react';

import Intro from '@/components/settings/Intro';
import { appGrid } from '@/components/connections/app-grid';
import AppList from '@/components/connections/AppList';
import ManagedApps from '@/components/connections/ManagedApps';
import ManagedForm from '@/components/connections/ManagedForm';
import RegisteredApps from '@/components/connections/RegisteredApps';
import ServerForm from '@/components/connections/ServerForm';
import ServerRow from '@/components/connections/ServerRow';
import Problem from '@/components/Problem';
import { askedOfComposio, managedOf } from '@/lib/composio';
import type { Composio, ManagedLibrary, ManagedPick } from '@/lib/composio';
import { appOf, askedFor, firstChoice } from '@/lib/connections';
import type { App, Found, Preset } from '@/lib/connections';
import { registrarOf } from '@/lib/registrars';
import type { RegisteredApp, Registrar } from '@/lib/registrars';
import type { Pickable, Server, SharedProps } from '@/lib/types';
import { replace } from '@/lib/focus';

interface Props {
    servers: Server[];
    /** Everyone to choose from, in any of the spaces. */
    nanos: Pickable[];
    apps: App[];
    /** What a search in the public list found, once there was one. */
    found?: Found;
    composio: Composio;
    /** What Composio has, once someone opened its apps. */
    managed?: ManagedLibrary;
    redirectAddress: string;
    registrars: Registrar[];
    registeredApps: RegisteredApp[];
    isAlone: boolean;
}

export default function Connections(props: Props) {
    const { nanos, apps, composio, isAlone } = props;
    const { flash, url } = usePage<SharedProps>();
    const [adding, setAdding] = useState<Preset | null>(() => askedFor(apps, url));
    const [managed, setManaged] = useState<ManagedPick | null>(null);
    /** What to look for at Composio, or nothing while its apps aren't open. */
    const [atComposio, setAtComposio] = useState(() => askedOfComposio(apps, url));
    // Kept, because the page reads its props again soon after it opens, and these are gone then...
    const [{ problem, nano_ids: picked }] = useState(flash);
    const access = firstChoice(nanos, picked);
    const sameThere = composio.on ? managedOf(adding?.app) : undefined;

    function close() {
        const opener = adding?.app ? `app-${adding.app.id}` : 'own-address';

        replace(
            () => {
                setAdding(null);
                setManaged(null);
            },
            () => document.getElementById(opener),
        );
    }

    function leaveComposio() {
        replace(
            () => setAtComposio(null),
            () => document.getElementById('open-composio'),
        );
    }

    return (
        <>
            <Head title="Apps" />
            <Intro>
                Give your nanos tools from other services. Only connect ones you trust: they see
                what your nanos send them. In a shared space, only you see what they return, but
                everyone reads what a nano writes from it.
            </Intro>
            {typeof problem === 'string' && <Problem text={problem} className="mb-4" />}
            {managed ? (
                <ManagedForm
                    pick={managed}
                    access={access}
                    servers={props.servers}
                    onClose={close}
                />
            ) : adding ? (
                <ServerForm
                    preset={adding}
                    registrar={registrarOf(adding.app, props.registrars)}
                    isAlone={isAlone}
                    redirectAddress={props.redirectAddress}
                    access={access}
                    servers={props.servers}
                    onManaged={sameThere && (() => setManaged(sameThere))}
                    onClose={close}
                />
            ) : atComposio !== null ? (
                <ManagedApps
                    composio={composio}
                    connected={props.servers.filter((server) => server.sign_in === 'managed')}
                    library={props.managed}
                    search={atComposio}
                    onSearch={setAtComposio}
                    onPick={setManaged}
                    onClose={leaveComposio}
                />
            ) : (
                <Overview {...props} onPick={setAdding} onComposio={setAtComposio} />
            )}
        </>
    );
}

interface OverviewProps extends Props {
    onPick: (preset: Preset) => void;
    /** Opens Composio's apps, with what to look for there. */
    onComposio: (words: string) => void;
}

/** What's connected, and what could be. */
function Overview({ onPick, onComposio, ...props }: OverviewProps) {
    const { servers, apps, registrars, registeredApps, composio } = props;
    const { runsInstall } = usePage<SharedProps>().props;
    // While it's off, only whoever can turn it on sees it...
    const hasComposio = composio.on || runsInstall;

    return (
        <>
            {servers.length > 0 && (
                <section aria-labelledby="connected" className="mb-10">
                    <h2 id="connected" className="mb-3 text-heading3 font-medium">
                        Your connected apps
                    </h2>
                    <ul className={appGrid}>
                        {servers.map((server) => (
                            <ServerRow key={server.id} server={server} app={appOf(server, apps)} />
                        ))}
                    </ul>
                </section>
            )}
            <AppList
                apps={apps}
                servers={servers}
                registrars={registrars}
                found={props.found}
                onPick={onPick}
                composio={hasComposio ? { on: composio.on, onOpen: onComposio } : undefined}
            />
            {registeredApps.length > 0 && (
                <RegisteredApps apps={registeredApps} isAlone={props.isAlone} />
            )}
        </>
    );
}
