import { useState } from 'react';

import AppButton from '@/components/connections/AppButton';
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
    /** Whether Composio's card is above, so it has to be clear what these are. */
    besideComposio: boolean;
    onPick: (preset: Preset) => void;
    /** Opens Composio's apps with what to look for there, if this person can use them. */
    onComposio?: (words: string) => void;
}

/** What the category is called whose apps reach many services. */
const ROUTERS = 'Data from many services';

/** The services someone can connect, to pick one from. */
export default function AppList({ apps, servers, registrars, ...props }: Props) {
    const { found, besideComposio, onPick, onComposio } = props;
    const [search, setSearch] = useState('');
    const groups = appsFor(apps, search, registrars);

    return (
        <section aria-labelledby="apps">
            <h3 id="apps" className="text-body-lg font-medium">
                {besideComposio ? 'Or connect an app directly' : 'Add an app'}
            </h3>
            <p className="mb-3 text-body-sm text-muted-foreground">
                {besideComposio
                    ? 'Without Composio in between. There are fewer of these, and some need a set-up first.'
                    : 'Pick one and sign in. Some need a set-up first.'}
            </p>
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
                        {category === ROUTERS &&
                            '. The company behind each is in between, and sees what your nanos send and get.'}
                    </h4>
                    <ul className="grid gap-2 sm:grid-cols-2">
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
                onComposio={onComposio && (() => onComposio(search))}
            />
        </section>
    );
}
