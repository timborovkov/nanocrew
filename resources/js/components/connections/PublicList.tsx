import { router } from '@inertiajs/react';
import { useState } from 'react';
import type { FormEvent } from 'react';

import Problem from '@/components/Problem';
import { Button } from '@/components/ui/button';
import { Input } from '@/components/ui/input';
import { presetOfListed } from '@/lib/connections';
import type { Found, Listed, Preset } from '@/lib/connections';
import { reveal } from '@/lib/reveal';

interface Props {
    /** What's typed above the list of apps, which is only sent when they ask for it. */
    search: string;
    found?: Found;
    onPick: (preset: Preset) => void;
}

/** Servers from the public registry, which nobody here has looked at. */
export default function PublicList({ search, found, onPick }: Props) {
    // Starts with what's typed above, until they change it here...
    const [typed, setTyped] = useState<string>();
    const [searched, setSearched] = useState<string>();
    const [searching, setSearching] = useState(false);
    const text = typed ?? search;
    const words = text.trim();

    function look(event: FormEvent) {
        event.preventDefault();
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
        <>
            <form onSubmit={look} className="mt-3 flex gap-2">
                <Input
                    type="search"
                    aria-label="Search the public list"
                    placeholder="At least 3 letters"
                    minLength={3}
                    value={text}
                    onChange={(event) => setTyped(event.target.value)}
                />
                <Button type="submit" variant="outline" disabled={searching || words.length < 3}>
                    {searching ? 'Searching' : 'Search'}
                </Button>
            </form>
            <div aria-live="polite" className="not-empty:mt-4">
                {searched !== undefined && !searching && found && (
                    <Results searched={searched} found={found} onPick={onPick} />
                )}
            </div>
        </>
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
