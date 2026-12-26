import { useState } from 'react';

import AppButton from '@/components/connections/AppButton';
import { appGrid } from '@/components/connections/app-grid';
import ComposioCard from '@/components/connections/ComposioCard';
import OtherWays from '@/components/connections/OtherWays';
import { Input } from '@/components/ui/input';
import { appsFor, isConnected, presetOf } from '@/lib/connections';
import type { App, Found, Preset } from '@/lib/connections';
import { setUpOf } from '@/lib/registrars';
import type { Registrar } from '@/lib/registrars';
import type { Server } from '@/lib/types';

interface Props {
    apps: App[];
    servers: Server[];
    registrars: Registrar[];
    found?: Found;
    onPick: (preset: Preset) => void;
    /** For whoever can use Composio or turn it on. It opens with what to look for there. */
    composio?: { on: boolean; onOpen: (words: string) => void };
}

/** What the category is called whose apps reach many services. */
const ROUTERS = 'Data from many services';

/** The services someone can connect, to pick one from. */
export default function AppList({ apps, servers, registrars, ...props }: Props) {
    const { found, onPick, composio } = props;
    const [search, setSearch] = useState('');
    const groups = appsFor(apps, search, registrars);

    return (
        <section aria-labelledby="apps">
            <div className="mb-4 flex flex-col gap-3 @2xl/settings:flex-row @2xl/settings:items-end @2xl/settings:justify-between">
                <div>
                    <h2 id="apps" className="text-heading3 font-medium">
                        Add an app
                    </h2>
                    <p className="text-body-sm text-muted-foreground">
                        Pick one and sign in. Some need a set-up first.
                    </p>
                </div>
                <Input
                    type="search"
                    aria-label="Search apps"
                    placeholder="Search apps"
                    value={search}
                    className="@2xl/settings:w-72"
                    onChange={(event) => setSearch(event.target.value)}
                />
            </div>
            {/* What someone looks for shows right under their words... */}
            {composio && !search.trim() && (
                <ComposioCard on={composio.on} onOpen={() => composio.onOpen('')} />
            )}
            <p role="status" className="text-body text-muted-foreground not-empty:mb-6">
                {groups.length === 0 && 'No app here goes by that.'}
            </p>
            {groups.map(([category, group]) => (
                <section key={category} aria-label={category} className="mb-8">
                    <h3 className="mb-2 text-body font-medium">{category}</h3>
                    {category === ROUTERS && (
                        <p className="-mt-1.5 mb-2 text-body-sm text-muted-foreground">
                            The company behind each is in between, and sees what your nanos send and
                            get.
                        </p>
                    )}
                    <ul className={appGrid}>
                        {group.map((app) => (
                            <li key={app.id}>
                                <AppButton
                                    app={app}
                                    connected={isConnected(app, servers)}
                                    setUp={setUpOf(app, registrars)}
                                    onPick={() => onPick(presetOf(app))}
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
                onComposio={composio?.on ? () => composio.onOpen(search) : undefined}
            />
        </section>
    );
}
