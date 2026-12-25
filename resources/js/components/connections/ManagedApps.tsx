import { router, usePage } from '@inertiajs/react';
import { useState } from 'react';
import type { FormEvent } from 'react';

import AppLogo from '@/components/connections/AppLogo';
import ComposioNotice from '@/components/connections/ComposioNotice';
import ComposioSetting from '@/components/connections/ComposioSetting';
import Problem from '@/components/Problem';
import { Button } from '@/components/ui/button';
import { Input } from '@/components/ui/input';
import type { Composio, ManagedApp, ManagedFound, ManagedPick } from '@/lib/composio';
import { toolCount } from '@/lib/connections';
import { reveal } from '@/lib/reveal';
import type { SharedProps } from '@/lib/types';

interface Props {
    composio: Composio;
    /** What Composio has, once someone asked. */
    found?: ManagedFound;
    onPick: (pick: ManagedPick) => void;
}

/** The apps someone can connect through Composio. While that's off, only whoever can turn it on sees it. */
export default function ManagedApps({ composio, found, onPick }: Props) {
    const { runsInstall } = usePage<SharedProps>().props;

    if (!composio.on && !runsInstall) {
        return null;
    }

    return (
        <section aria-labelledby="more-apps" className="mt-10 space-y-3">
            <h3 id="more-apps" className="text-body-lg font-medium">
                More apps through Composio
            </h3>
            <p className="text-body-sm">
                {composio.on
                    ? 'Hundreds of apps, each with a click and a sign-in.'
                    : 'Off. With a key from Composio, connecting hundreds more apps only takes a click and a sign-in, and nobody has to register one.'}
            </p>
            <ComposioNotice />
            {composio.on && <Finder found={found} onPick={onPick} />}
            {runsInstall && <ComposioSetting composio={composio} />}
        </section>
    );
}

function Finder({ found, onPick }: Pick<Props, 'found' | 'onPick'>) {
    const [words, setWords] = useState('');
    const [searching, setSearching] = useState(false);

    function search(event: FormEvent) {
        event.preventDefault();
        router.reload({
            only: ['managed'],
            data: { managed: words.trim() },
            preserveUrl: true,
            onStart: () => setSearching(true),
            onFinish: () => setSearching(false),
        });
    }

    return (
        <>
            <form onSubmit={search} className="flex gap-2">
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
            <AppLogo name={name} className="size-10" />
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
