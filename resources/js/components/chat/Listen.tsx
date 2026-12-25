import { Link, usePage } from '@inertiajs/react';
import { PauseIcon, PlayIcon, SquareIcon } from 'lucide-react';
import { useRef } from 'react';

import {
    AlertDialog,
    AlertDialogAction,
    AlertDialogCancel,
    AlertDialogContent,
    AlertDialogDescription,
    AlertDialogFooter,
    AlertDialogHeader,
    AlertDialogTitle,
} from '@/components/ui/alert-dialog';
import OtherModels from '@/components/OtherModels';
import { Button } from '@/components/ui/button';
import { Spinner } from '@/components/ui/spinner';
import {
    agreeToRead,
    pauseReading,
    readAloud,
    readOnDevice,
    resumeReading,
    stopReading,
    useAloud,
} from '@/lib/aloud';
import type { Playing, Reading } from '@/lib/aloud';
import type { SharedProps } from '@/lib/types';
import { whereTextGoes } from '@/lib/voices';

interface Props {
    place: string;
    /** The key of the message. */
    name: string;
}

/** Reads a message aloud, unless they turned that off. */
export function ListenButton({ place, name }: Props) {
    const { voice } = usePage<SharedProps>().props;

    return voice && voice.aloud.speaks !== 'off' ? (
        <PlayButtons reading={{ place, key: name }} label="Read aloud" />
    ) : null;
}

/** Play, and once it plays, pause and stop. */
export function PlayButtons({ reading, label }: { reading: Reading; label: string }) {
    const { voice } = usePage<SharedProps>().props;
    const playing = useAloud(reading.place, reading.key);
    const button = useRef<HTMLButtonElement>(null);
    const step = playing?.step;
    const isOn = step === 'loading' || step === 'playing' || step === 'paused';

    function press() {
        if (step === 'playing') {
            pauseReading();
        } else if (step === 'paused') {
            resumeReading();
        } else if (step !== 'loading' && voice) {
            readAloud(reading, voice.aloud);
        }
    }

    return (
        <span className="flex">
            <span role="status" className="sr-only">
                {step === 'loading' && 'Loading the sound'}
            </span>
            <Button
                ref={button}
                variant="ghost"
                size="icon-sm"
                aria-label={step === 'playing' ? 'Pause' : step === 'paused' ? 'Go on' : label}
                aria-disabled={step === 'loading'}
                className="text-muted-foreground"
                onClick={press}
            >
                {step === 'loading' ? (
                    <Spinner />
                ) : step === 'playing' ? (
                    <PauseIcon />
                ) : (
                    <PlayIcon />
                )}
            </Button>
            {isOn && (
                <Button
                    variant="ghost"
                    size="icon-sm"
                    aria-label="Stop reading"
                    className="text-muted-foreground"
                    onClick={() => {
                        // This one goes away, and whoever uses the keyboard should stay here...
                        button.current?.focus();
                        stopReading();
                    }}
                >
                    <SquareIcon className="size-3 fill-current" />
                </Button>
            )}
        </span>
    );
}

/** What there is to say about reading a message aloud, below it. */
export function ListenNote({ place, name }: Props) {
    const playing = useAloud(place, name);

    if (playing?.step === 'notice') {
        return <Notice playing={playing} />;
    }

    return playing?.step === 'problem' ? <ListenProblem playing={playing} /> : null;
}

export function ListenProblem({ playing: { problem, inSettings } }: { playing: Playing }) {
    return (
        <p role="alert" className="mt-1 px-1 text-body-sm wrap-anywhere">
            {problem}{' '}
            {inSettings && (
                <Link href="/settings/voice" className="text-link hover:underline">
                    Open Settings
                </Link>
            )}
        </p>
    );
}

/** Says who gets the text, before they get it for the first time. */
function Notice({ playing: { speaker, isMoved } }: { playing: Playing }) {
    const cancel = useRef<HTMLButtonElement>(null);

    return (
        <AlertDialog open onOpenChange={(open) => !open && stopReading()}>
            <AlertDialogContent initialFocus={cancel}>
                <AlertDialogHeader>
                    <AlertDialogTitle>
                        {isMoved ? 'The text goes somewhere else now' : 'Where the text goes'}
                    </AlertDialogTitle>
                    <AlertDialogDescription>
                        {speaker && whereTextGoes(speaker)} Your device can read it instead. That’s
                        free and sends nothing.
                    </AlertDialogDescription>
                </AlertDialogHeader>
                <OtherModels />
                <AlertDialogFooter>
                    <AlertDialogCancel ref={cancel}>Cancel</AlertDialogCancel>
                    <Button variant="secondary" onClick={readOnDevice}>
                        Use my device
                    </Button>
                    <AlertDialogAction onClick={agreeToRead}>Read aloud</AlertDialogAction>
                </AlertDialogFooter>
            </AlertDialogContent>
        </AlertDialog>
    );
}
