import { usePage } from '@inertiajs/react';
import { ArrowLeftIcon } from 'lucide-react';
import type { FormEvent } from 'react';

import AppLogo from '@/components/connections/AppLogo';
import ComposioNotice from '@/components/connections/ComposioNotice';
import ComposioSetting from '@/components/connections/ComposioSetting';
import Problem from '@/components/Problem';
import { Button } from '@/components/ui/button';
import { Input } from '@/components/ui/input';
import type { ManagedSearch } from '@/lib/use-managed-search';
import type { Composio, ManagedApp, ManagedFound, ManagedPick } from '@/lib/composio';
import { toolCount } from '@/lib/connections';
import { reveal } from '@/lib/reveal';
import type { SharedProps } from '@/lib/types';

interface Props {
    composio: Composio;
    /** What Composio has, once someone asked. */
    found?: ManagedFound;
    search: ManagedSearch;
    onPick: (pick: ManagedPick) => void;
    onClose: () => void;
}

/** The apps someone can connect through Composio, and what whoever runs the server can change about it. */
export default function ManagedApps({ composio, found, search, onPick, onClose }: Props) {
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
            {composio.on && <Finder found={found} search={search} onPick={onPick} />}
            {runsInstall && <ComposioSetting composio={composio} />}
        </section>
    );
}

function Finder({ found, search, onPick }: Pick<Props, 'found' | 'search' | 'onPick'>) {
    const { words, setWords, searching, look } = search;

    function submit(event: FormEvent) {
        event.preventDefault();
        look(words);
    }

    return (
        <>
            <form onSubmit={submit} className="flex gap-2">
                <Input
                    type="search"
                    aria-label="Search Composio’s apps"
                    placeholder="Search, or leave it empty for the most used"
                    maxLength={100}
                    value={words}
                    onChange={(event) => setWords(event.target.value)}
                />
                <Button type="submit" variant="outline" disabled={searching}>
                    {searching ? 'Searching' : 'Search'}
                </Button>
            </form>
            <div aria-live="polite">
                {!searching && found && <Results found={found} onPick={onPick} />}
            </div>
        </>
    );
}

interface ResultsProps {
    found: NonNullable<ManagedFound>;
    onPick: (pick: ManagedPick) => void;
}

function Results({ found, onPick }: ResultsProps) {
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
                <Row key={app.id} app={app} onPick={() => onPick(app)} />
            ))}
        </ul>
    );
}

function Row({ app, onPick }: { app: ManagedApp; onPick: () => void }) {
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
            <Button variant="outline" size="sm" aria-label={`Connect ${name}`} onClick={onPick}>
                Connect
            </Button>
        </li>
    );
}
