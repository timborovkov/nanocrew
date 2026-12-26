import { router, usePage } from '@inertiajs/react';
import { useState } from 'react';

import DropZone from '@/components/chat/DropZone';
import ComputerButtons from '@/components/computer/ComputerButtons';
import ComputerStatus from '@/components/computer/ComputerStatus';
import FilesFromBefore from '@/components/computer/FilesFromBefore';
import FileBrowser from '@/components/computer/FileBrowser';
import type { Place } from '@/components/computer/FileBrowser';
import OpenTerminal from '@/components/computer/OpenTerminal';
import Screens from '@/components/computer/Screens';
import Tailscale from '@/components/computer/Tailscale';
import { Spinner } from '@/components/ui/spinner';
import { useLiveProp } from '@/lib/feed';
import type { Computer, Nano } from '@/lib/types';
import { isStarting, uploadProblem } from '@/lib/workspace';

/** Send files one after another, for as long as `send` asks for the next. */
function inOrder(
    [file, ...rest]: File[],
    send: (file: File, rest: File[], next: () => void) => void,
): void {
    if (file) {
        send(file, rest, () => inOrder(rest, send));
    }
}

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
    // An archived nano takes no new work, and neither does its computer...
    const archived = nano.archived_at !== null;
    const starting = isStarting(computer);

    function upload(files: File[]) {
        inOrder(files, uploadOne);
    }

    function uploadOne(file: File, rest: File[], next: () => void) {
        const problem = whyNoUpload([file, ...rest]);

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
                        next();
                    }
                },
            },
        );
    }

    function whyNoUpload(files: File[]): string | undefined {
        if (busy) {
            return 'Wait until it’s done with the last change, then try again.';
        }

        if (starting) {
            return 'Wait until the computer has started, then try again.';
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
                <Screens nano={nano} computer={computer} />
                <div className="flex flex-wrap items-center gap-2">
                    <ComputerStatus computer={computer} archived={archived} />
                    <div className="flex flex-wrap gap-2">
                        <ComputerButtons
                            nano={nano}
                            computer={computer}
                            archived={archived}
                            busy={busy}
                            visit={visit}
                            onReset={() => setPlace({ folder: '' })}
                        />
                        {!archived && (
                            <OpenTerminal
                                path={`/nanos/${nano.id}/terminal`}
                                title={`${nano.name}’s terminal`}
                                about={`Programs here can see what you type, so never type a password. ${nano.name} keeps working meanwhile, and what you start ends when you close this.`}
                                starting={`Connecting. If ${nano.name}’s computer is off, it starts first, which can take a few minutes.`}
                            />
                        )}
                    </div>
                </div>
                {computer.browser_moved && (
                    <p className="text-body text-muted-foreground">
                        Its browser moved to a place that programs on the computer can’t reach,
                        which signed it out everywhere. Take control to sign in again.
                    </p>
                )}
                {error && (
                    <p role="alert" className="text-body text-destructive">
                        {error}
                    </p>
                )}
                {computer.before && !archived && (
                    <FilesFromBefore
                        nano={nano}
                        before={computer.before}
                        busy={busy}
                        visit={visit}
                    />
                )}
                {computer.tailnet && !archived && (
                    <Tailscale
                        nano={nano}
                        tailnet={computer.tailnet}
                        disabled={busy || starting}
                        visit={visit}
                    />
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
