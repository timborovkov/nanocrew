import { router } from '@inertiajs/react';
import { useState } from 'react';

import Problem from '@/components/Problem';
import { Button } from '@/components/ui/button';
import { presetOfListed } from '@/lib/connections';
import type { Found, Listed, Preset } from '@/lib/connections';
import { reveal } from '@/lib/reveal';

interface Props {
    /** What's typed above, which is only sent when they ask for it. */
    search: string;
    found?: Found;
    onPick: (preset: Preset) => void;
}

/** Servers from the public registry, which nobody here has looked at. */
export default function PublicList({ search, found, onPick }: Props) {
    const [searched, setSearched] = useState<string>();
    const [searching, setSearching] = useState(false);
    const words = search.trim();

    function look() {
        router.reload({
            only: ['found'],
            data: { search: words },
            preserveUrl: true,
            onStart: () => setSearching(true),
            onSuccess: () => setSearched(words),
            onFinish: () => setSearching(false),
        });
    }

    return (
        <section aria-labelledby="public-list" className="mt-8">
            <h4 id="public-list" className="mb-1 text-body font-medium">
                Not here?
            </h4>
            <p className="mb-3 text-body-sm text-muted-foreground">
                Look in the public list of MCP servers. Anyone can add to it, and Nanocrew hasn’t
                checked what’s in it. What you search for is sent to
                registry.modelcontextprotocol.io.
            </p>
            <Button variant="outline" disabled={searching || words.length < 3} onClick={look}>
                {searching ? 'Searching' : 'Search the public list'}
            </Button>
            {words.length < 3 && (
                <p className="mt-2 text-body-sm text-muted-foreground">
                    First type what you’re looking for in the search above.
                </p>
            )}
            <div aria-live="polite" className="mt-4">
                {searched !== undefined && !searching && found && (
                    <Results searched={searched} found={found} onPick={onPick} />
                )}
            </div>
        </section>
    );
}

interface ResultsProps {
    searched: string;
    found: NonNullable<Found>;
    onPick: (preset: Preset) => void;
}

function Results({ searched, found, onPick }: ResultsProps) {
    if (found.kind === 'problem') {
        return <Problem text={found.problem} />;
    }

    if (found.servers.length === 0) {
        return (
            <p className="text-body text-muted-foreground">
                Nothing called “{searched}” there can be connected from here.
            </p>
        );
    }

    return (
        <>
            <p className="mb-2 text-body-sm">“{searched}” in the public list, not checked by us:</p>
            <ul className="divide-y overflow-hidden rounded-xl border">
                {found.servers.map((server) => (
                    <ListedRow
                        key={server.id}
                        server={server}
                        onPick={() => onPick(presetOfListed(server))}
                    />
                ))}
            </ul>
        </>
    );
}

function ListedRow({ server, onPick }: { server: Listed; onPick: () => void }) {
    const name = reveal(server.name);

    return (
        <li className="flex items-start gap-4 px-4 py-3">
            <div className="min-w-0 flex-1 wrap-anywhere">
                <p className="text-body font-medium">{name}</p>
                <p className="text-body-sm">{reveal(server.about)}</p>
                <p className="text-body-sm text-muted-foreground">
                    By {reveal(server.id)}, at {server.address}
                </p>
            </div>
            <Button variant="outline" size="sm" aria-label={`Add ${name}`} onClick={onPick}>
                Add
            </Button>
        </li>
    );
}
