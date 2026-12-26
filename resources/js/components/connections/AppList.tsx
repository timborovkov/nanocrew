import { usePage } from '@inertiajs/react';
import { useState } from 'react';

import AppButton from '@/components/connections/AppButton';
import OtherWays from '@/components/connections/OtherWays';
import { Input } from '@/components/ui/input';
import { COMPOSIO } from '@/lib/composio';
import type { Composio } from '@/lib/composio';
import { appsFor, isConnected, presetOf } from '@/lib/connections';
import type { App, Found, Preset } from '@/lib/connections';
import { setUpOf } from '@/lib/registrars';
import type { Registrar } from '@/lib/registrars';
import type { Server, SharedProps } from '@/lib/types';

interface Props {
    apps: App[];
    servers: Server[];
    registrars: Registrar[];
    composio: Composio;
    found?: Found;
    onPick: (preset: Preset) => void;
    /** Opens Composio's apps, with what to look for there. */
    onComposio: (words: string) => void;
}

/** The services someone can connect, to pick one from. */
export default function AppList({ apps, servers, registrars, composio, ...props }: Props) {
    const { found, onPick, onComposio } = props;
    const { runsInstall } = usePage<SharedProps>().props;
    const [search, setSearch] = useState('');
    // While it's off, only whoever can turn it on sees it...
    const all = composio.on || runsInstall ? [COMPOSIO, ...apps] : apps;
    const groups = appsFor(all, search, registrars);

    return (
        <section aria-labelledby="apps">
            <h3 id="apps" className="mb-3 text-body-lg font-medium">
                Add an app
            </h3>
            <Input
                type="search"
                aria-label="Search apps"
                placeholder="Search apps"
                value={search}
                className="mb-6"
                onChange={(event) => setSearch(event.target.value)}
            />
            <p role="status" className="text-body text-muted-foreground not-empty:mb-6">
                {groups.length === 0 && 'No app here goes by that.'}
            </p>
            {groups.map(([category, group]) => (
                <section key={category} aria-label={category} className="mb-6">
                    <h4 className="mb-2 text-body-sm text-muted-foreground">
                        {category}
                        {category === COMPOSIO.category &&
                            '. The company behind each is in between, and sees what your nanos send and get.'}
                    </h4>
                    <ul className="grid gap-2 sm:grid-cols-2">
                        {group.map((app) => (
                            <li key={app.id}>
                                <AppButton
                                    app={app}
                                    connected={isConnected(app, servers)}
                                    setUp={
                                        app === COMPOSIO && !composio.on
                                            ? 'One-time set-up'
                                            : setUpOf(app, registrars)
                                    }
                                    onPick={() =>
                                        app === COMPOSIO ? onComposio('') : onPick(presetOf(app))
                                    }
                                />
                            </li>
                        ))}
                    </ul>
                </section>
            ))}
            <OtherWays
                search={search}
                found={found}
                onPick={onPick}
                onComposio={composio.on ? () => onComposio(search) : undefined}
            />
        </section>
    );
}
