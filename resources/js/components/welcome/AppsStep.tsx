import { Link, usePage } from '@inertiajs/react';
import { useState } from 'react';

import AppButton from '@/components/connections/AppButton';
import AppLogo from '@/components/connections/AppLogo';
import ServerForm from '@/components/connections/ServerForm';
import Problem from '@/components/Problem';
import WelcomeStep from '@/components/welcome/WelcomeStep';
import { appOf, isConnected, presetOf } from '@/lib/connections';
import type { App } from '@/lib/connections';
import { registrarOf } from '@/lib/registrars';
import { firstApps } from '@/lib/setup';
import type { WelcomeProps } from '@/lib/setup';
import { replace } from '@/lib/focus';

/** There may be no nano to pick yet, so it's for all of someone's. */
const EVERY_NANO = { all_nanos: true, nano_ids: [] };

/** A few well-known apps to connect. Nothing here has to be done, and nothing is picked for anyone. */
export default function AppsStep(props: WelcomeProps) {
    const { step, steps, apps, servers, registrars } = props;
    const { flash } = usePage();
    // Kept, because reading the page's props again takes it away...
    const [problem] = useState(flash.problem);
    const [picked, setPicked] = useState<App | null>(null);
    const adding = picked && !isConnected(picked, servers) ? picked : null;

    return (
        <WelcomeStep
            step={step}
            steps={steps}
            title="Connect your apps"
            about={
                <p>
                    Only if you like: nanos work without any. An app gets what your nanos send it,
                    so connect the ones you trust with that.
                    {!props.isAlone &&
                        ' In a shared space, only you see what it returns, but everyone reads what a nano writes from it.'}
                </p>
            }
            done={servers.length > 0 && !adding}
        >
            {typeof problem === 'string' && !adding && <Problem text={problem} className="mb-4" />}
            {servers.length > 0 && (
                <ul aria-label="Connected" className="mb-6 space-y-3">
                    {servers.map((server) => (
                        <li key={server.id} className="flex items-center gap-3">
                            <AppLogo
                                app={appOf(server, apps)?.id ?? server.managed_app}
                                name={server.name}
                            />
                            <span className="min-w-0 flex-1 truncate text-body font-medium">
                                {server.name}
                            </span>
                            <span className="text-body-sm text-muted-foreground">
                                {server.problem ? 'Needs a look in Settings' : 'Connected'}
                            </span>
                        </li>
                    ))}
                </ul>
            )}
            {adding ? (
                <ServerForm
                    key={adding.id}
                    preset={presetOf(adding)}
                    registrar={registrarOf(adding, registrars)}
                    isAlone={props.isAlone}
                    redirectAddress={props.redirectAddress}
                    access={EVERY_NANO}
                    servers={servers}
                    onClose={() =>
                        replace(
                            () => setPicked(null),
                            () => document.getElementById(`app-${adding.id}`),
                        )
                    }
                />
            ) : (
                <>
                    <ul aria-label="Apps to connect" className="grid gap-2 sm:grid-cols-2">
                        {firstApps(apps, registrars, servers).map((app) => (
                            <li key={app.id}>
                                <AppButton app={app} onPick={() => setPicked(app)} />
                            </li>
                        ))}
                    </ul>
                    <p className="mt-4 text-body-sm text-muted-foreground">
                        There are more in{' '}
                        <Link href="/settings/connections" className="text-link hover:underline">
                            Settings, under Apps
                        </Link>
                        , also ones that need a set-up first, and any with an address of your own.
                    </p>
                </>
            )}
        </WelcomeStep>
    );
}
