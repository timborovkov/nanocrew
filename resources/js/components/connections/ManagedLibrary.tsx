import { router } from '@inertiajs/react';
import { useEffect, useState } from 'react';

import Choice from '@/components/Choice';
import AppButton from '@/components/connections/AppButton';
import { appGrid } from '@/components/connections/app-grid';
import Problem from '@/components/Problem';
import { Button } from '@/components/ui/button';
import { Input } from '@/components/ui/input';
import { Skeleton } from '@/components/ui/skeleton';
import { categoriesOf, lookIn } from '@/lib/composio';
import type { ManagedApp, ManagedLibrary as Library, ManagedPick } from '@/lib/composio';
import { toolCount } from '@/lib/connections';
import { reveal } from '@/lib/reveal';
import type { Server } from '@/lib/types';

/** How many show at first, and how many more each time. */
const STEP = 24;

interface Props {
    /** The page has it in an optional prop `managed`, which any visit to the whole page takes away. */
    library?: Library;
    connected: Server[];
    search: string;
    onSearch: (words: string) => void;
    onPick: (pick: ManagedPick) => void;
}

/** Every app that Composio has a sign-in for, to browse and search. */
export default function ManagedLibrary({ library, ...shelves }: Props) {
    const [failed, setFailed] = useState(false);
    const isMissing = library === undefined;

    function load() {
        let came = false;

        router.reload({
            only: ['managed'],
            onStart: () => setFailed(false),
            onSuccess: () => {
                came = true;
            },
            onFinish: () => setFailed(!came),
        });
    }

    useEffect(() => {
        if (isMissing) {
            load();
        }
    }, [isMissing]);

    return (
        <section aria-labelledby="library" className="space-y-3">
            <h3 id="library" className="text-body-lg font-medium">
                Pick an app to connect
            </h3>
            {library?.kind === 'apps' ? (
                <Shelves {...shelves} apps={library.apps} />
            ) : library || failed ? (
                <div className="space-y-3">
                    <Problem text={library?.problem ?? 'The apps couldn’t be loaded.'} />
                    <Button variant="outline" onClick={load}>
                        Try again
                    </Button>
                </div>
            ) : (
                <div role="status" aria-label="Loading apps" className={appGrid}>
                    {['a', 'b', 'c', 'd', 'e', 'f'].map((key) => (
                        <Skeleton key={key} className="h-22 rounded-xl" />
                    ))}
                </div>
            )}
        </section>
    );
}

interface ShelvesProps extends Omit<Props, 'library'> {
    apps: ManagedApp[];
}

function Shelves({ apps, connected, search, onSearch, onPick }: ShelvesProps) {
    const [category, setCategory] = useState('');
    const [shown, setShown] = useState(STEP);
    const found = lookIn(apps, search, category);
    const connectedApps = new Set(connected.map((server) => server.managed_app));
    const categories = [
        { value: '', label: `All ${apps.length} apps` },
        ...categoriesOf(apps).map(({ name, count }) => ({
            value: name,
            label: `${name} (${count})`,
        })),
    ];

    return (
        <>
            <div className="flex flex-col gap-2 sm:flex-row">
                <Input
                    type="search"
                    aria-label="Search Composio’s apps"
                    placeholder="Search, for example Gmail"
                    value={search}
                    className="sm:flex-1"
                    onChange={(event) => {
                        onSearch(event.target.value);
                        setShown(STEP);
                    }}
                />
                <Choice
                    aria-label="Category"
                    value={category}
                    options={categories}
                    className="sm:w-56"
                    onChange={(chosen) => {
                        setCategory(chosen);
                        setShown(STEP);
                    }}
                />
            </div>
            <p role="status" className="text-body-sm text-muted-foreground">
                {found.length === 0
                    ? 'Composio has no app like that which you can just sign in to.'
                    : search.trim() || category
                      ? `${found.length} found`
                      : 'The most used ones come first.'}
            </p>
            {found.length === 0 && (
                <Button
                    variant="outline"
                    onClick={() => {
                        onSearch('');
                        setCategory('');
                    }}
                >
                    Show all apps
                </Button>
            )}
            <ul className={appGrid}>
                {found.slice(0, shown).map((app) => (
                    <li key={app.id}>
                        <AppButton
                            app={{
                                id: app.id,
                                name: reveal(app.name),
                                about: reveal(app.about) || toolCount(app.tools),
                            }}
                            connected={connectedApps.has(app.id)}
                            onPick={() => onPick(app)}
                        />
                    </li>
                ))}
            </ul>
            {found.length > shown && (
                <Button variant="outline" onClick={() => setShown(shown + STEP)}>
                    Show more
                </Button>
            )}
        </>
    );
}
