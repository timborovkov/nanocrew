import { router, usePage } from '@inertiajs/react';
import { useState } from 'react';

import DropZone from '@/components/chat/DropZone';
import ConfirmButton from '@/components/ConfirmButton';
import FileBrowser from '@/components/computer/FileBrowser';
import type { Place } from '@/components/computer/FileBrowser';
import LiveScreen from '@/components/computer/LiveScreen';
import Screenshot from '@/components/Screenshot';
import { Button } from '@/components/ui/button';
import { Spinner } from '@/components/ui/spinner';
import { useLiveProp } from '@/lib/feed';
import type { Computer, Nano } from '@/lib/types';
import { uploadProblem } from '@/lib/workspace';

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
        onNetworkError: () => {
            setError('That didn’t go through. Check your connection and try again.');

            return false;
        },
        onFinish: () => setBusy(false),
    };
    const url = `/nanos/${nano.id}/computer`;
    // An archived nano takes no new work, and neither does its computer...
    const archived = nano.archived_at !== null;

    /** Upload files one after another, until one fails. */
    function upload(files: File[]) {
        const [file, ...rest] = files;

        if (!file) {
            return;
        }

        const problem = whyNoUpload(files);

        if (problem) {
            setError(problem);

            return;
        }

        let saved = false;

        router.post(
            `/nanos/${nano.id}/files`,
            { folder: place.folder, file },
            {
                ...visit,
                onSuccess: () => {
                    saved = true;
                },
                onError: (errors) => {
                    visit.onError(errors);

                    if (rest.length > 0) {
                        setError((reason) => `${reason} The files after it weren’t uploaded.`);
                    }
                },
                onFinish: () => {
                    visit.onFinish();

                    if (saved) {
                        upload(rest);
                    }
                },
            },
        );
    }

    function whyNoUpload(files: File[]): string | undefined {
        if (busy) {
            return 'Wait until it’s done with the last change, then try again.';
        }

        return computer?.state === 'on'
            ? uploadProblem(files)
            : 'Start the computer first, then add your files.';
    }

    return (
        <DropZone
            label={`${nano.name}’s computer`}
            hint={`Drop files to put them on ${nano.name}’s computer`}
            closed={archived}
            onFiles={(files) => {
                // Back to the folder they land in...
                setPlace({ folder: place.folder });
                upload(files);
            }}
        >
            <div className="min-h-0 flex-1 space-y-6 overflow-y-auto p-4">
                <Picture nano={nano} computer={computer} />
                <div className="flex flex-wrap items-center gap-2">
                    <div className="min-w-0 flex-1">
                        <p className="text-body font-medium" role="status">
                            {STATES[computer.state]}
                        </p>
                        <p className="text-label text-muted-foreground">
                            {about(computer, archived)}
                        </p>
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
                            screenshots. Its browser is signed out everywhere. Its chat and memory
                            stay.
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
                        onUpload={upload}
                    />
                )}
            </div>
        </DropZone>
    );
}

/** The screen while the computer is on, and otherwise the last screenshot of it. */
function Picture({ nano, computer }: { nano: Nano; computer: Computer }) {
    if (computer.state === 'on' && computer.browser === 'ready') {
        return <LiveScreen nano={nano} />;
    }

    return (
        computer.screenshot && (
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
        )
    );
}

function about({ state, browser }: Computer, archived: boolean): string {
    if (state === 'unavailable') {
        return 'It isn’t answering. Check that Docker is running or, on Railway, that RAILWAY_SANDBOX_TOKEN is set.';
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
