import { router, usePage } from '@inertiajs/react';
import { useState } from 'react';

import ConfirmButton from '@/components/ConfirmButton';
import FileBrowser from '@/components/computer/FileBrowser';
import type { Place } from '@/components/computer/FileBrowser';
import Screenshot from '@/components/Screenshot';
import { Button } from '@/components/ui/button';
import { Spinner } from '@/components/ui/spinner';
import { useLiveProp } from '@/lib/feed';
import type { Computer, Nano } from '@/lib/types';

const STATES = { on: 'On', off: 'Asleep', unavailable: 'Not available' };

export default function ComputerPanel({ nano }: { nano: Nano }) {
    const { props } = usePage<{ computer?: Computer }>();
    const [place, setPlace] = useState<Place>({ folder: '' });
    const [computer, setComputer] = useState(props.computer);
    const [error, setError] = useState<string | null>(null);
    const [busy, setBusy] = useState(false);

    useLiveProp('computer', place);

    // Other visits don't load this prop, so hold on to the last one...
    if (props.computer && props.computer !== computer) {
        setComputer(props.computer);

        // What went wrong while it was on says nothing about it being off...
        if (props.computer.state !== computer?.state) {
            setError(null);
        }
    }

    if (!computer) {
        return (
            <div className="flex justify-center p-8">
                <Spinner aria-label="Loading" />
            </div>
        );
    }

    const visit = {
        preserveScroll: true,
        preserveState: true,
        onStart: () => {
            setBusy(true);
            setError(null);
        },
        onError: (errors: Record<string, string>) =>
            setError(Object.values(errors)[0] ?? 'That didn’t work.'),
        onFinish: () => setBusy(false),
    };
    const url = `/nanos/${nano.id}/computer`;
    // An archived nano takes no new work, and neither does its computer...
    const archived = nano.archived_at !== null;

    return (
        <div className="space-y-6 p-4">
            {computer.screenshot && (
                <figure className="overflow-hidden rounded-xl border bg-muted">
                    <Screenshot
                        key={computer.screenshot.id}
                        nanoId={nano.id}
                        id={computer.screenshot.id}
                    />
                    <figcaption className="truncate border-t bg-card px-3 py-2 text-label text-muted-foreground">
                        {computer.screenshot.address}
                    </figcaption>
                </figure>
            )}
            <div className="flex flex-wrap items-center gap-2">
                <div className="min-w-0 flex-1">
                    <p className="text-body font-medium" role="status">
                        {STATES[computer.state]}
                    </p>
                    <p className="text-label text-muted-foreground">{about(computer, archived)}</p>
                </div>
                {computer.state === 'on' && (
                    <Button
                        variant="secondary"
                        disabled={busy}
                        onClick={() => router.put(url, { on: false }, visit)}
                    >
                        Stop
                    </Button>
                )}
                {computer.state !== 'on' && !archived && (
                    <Button
                        variant="secondary"
                        disabled={busy}
                        onClick={() => router.put(url, { on: true }, visit)}
                    >
                        {busy ? 'Starting…' : 'Start'}
                    </Button>
                )}
                {!archived && (
                    <ConfirmButton
                        label="Reset"
                        title={`Reset ${nano.name}’s computer?`}
                        action="Reset computer"
                        disabled={busy}
                        onConfirm={() =>
                            router.delete(url, {
                                ...visit,
                                onSuccess: () => setPlace({ folder: '' }),
                            })
                        }
                    >
                        This deletes every file on it, everything installed on it, and its
                        screenshots. Its chat and memory stay.
                    </ConfirmButton>
                )}
            </div>
            {error && (
                <p role="alert" className="text-body text-destructive">
                    {error}
                </p>
            )}
            {computer.state === 'on' && (
                <FileBrowser
                    nano={nano}
                    computer={computer}
                    place={place}
                    busy={busy}
                    readOnly={archived}
                    visit={visit}
                    onOpen={(next) => {
                        setError(null);
                        setPlace(next);
                    }}
                />
            )}
        </div>
    );
}

function about({ state, browser }: Computer, archived: boolean): string {
    if (state === 'unavailable') {
        return 'Docker isn’t answering. Check that it’s running.';
    }

    if (archived) {
        return state === 'on'
            ? 'Its nano is archived, so you can only look.'
            : 'It stays asleep while its nano is archived. Its files are kept.';
    }

    if (state === 'off') {
        return 'It wakes up when the nano needs it. Start it to see its files.';
    }

    return {
        ready: 'It has internet access and a browser.',
        offline: 'It has no internet access.',
        missing: 'It has internet access, but no browser.',
    }[browser];
}
