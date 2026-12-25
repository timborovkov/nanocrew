import { Link, usePage } from '@inertiajs/react';
import { useState } from 'react';

import AppLogo from '@/components/connections/AppLogo';
import PublicList from '@/components/connections/PublicList';
import { Badge } from '@/components/ui/badge';
import { Button } from '@/components/ui/button';
import { buttonVariants } from '@/components/ui/button-variants';
import { Input } from '@/components/ui/input';
import { newApi } from '@/lib/apis';
import { CUSTOM, appsFor, isConnected, presetOf } from '@/lib/connections';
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
}

/** The services someone can connect, to pick one from. */
export default function AppList({ apps, servers, registrars, found, onPick }: Props) {
    const { url } = usePage();
    const [search, setSearch] = useState('');
    const groups = appsFor(apps, search, registrars);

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
                    <h4 className="mb-2 text-body-sm text-muted-foreground">{category}</h4>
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
            <PublicList search={search} found={found} onPick={onPick} />
            <h4 className="mt-8 mb-1 text-body font-medium">Not in the list?</h4>
            <p className="mb-3 text-body-sm text-muted-foreground">
                Any service with an MCP server works, also one you run yourself. So does an API that
                comes with an OpenAPI description.
            </p>
            <div className="flex flex-wrap gap-2">
                <Button variant="outline" onClick={() => onPick(CUSTOM)}>
                    Enter an address
                </Button>
                <Link href={newApi(url)} className={buttonVariants({ variant: 'outline' })}>
                    Add an API
                </Link>
            </div>
        </section>
    );
}

interface AppButtonProps {
    app: App;
    connected: boolean;
    /** What it takes before the first sign-in, if a click isn't enough. */
    setUp: string | null;
    onPick: () => void;
}

function AppButton({ app, connected, setUp, onPick }: AppButtonProps) {
    return (
        <button
            type="button"
            onClick={onPick}
            className="flex h-full w-full items-center gap-3 rounded-xl border p-3 text-left outline-none transition-colors hover:bg-accent focus-visible:border-ring focus-visible:ring-3 focus-visible:ring-ring/50"
        >
            <AppLogo app={app.id} name={app.name} className="size-10" />
            <span className="min-w-0 flex-1">
                <span className="flex w-full items-center justify-between gap-2 text-body font-medium">
                    {app.name}
                    {connected ? (
                        <Badge variant="secondary">Connected</Badge>
                    ) : (
                        setUp && (
                            <span className="shrink-0 text-label font-normal text-muted-foreground">
                                {setUp}
                            </span>
                        )
                    )}
                </span>
                <span className="block text-body-sm text-muted-foreground">{app.about}</span>
            </span>
        </button>
    );
}
