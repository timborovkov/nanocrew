import { Link } from '@inertiajs/react';
import { CheckIcon, MicIcon, XIcon } from 'lucide-react';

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
import { Button } from '@/components/ui/button';
import { Spinner } from '@/components/ui/spinner';
import { agreeToListen, cancelDictation, finishDictation, retryDictation } from '@/lib/dictation';
import type { Dictation } from '@/lib/dictation';
import { barHeight, clock } from '@/lib/speech';
import type { Listener } from '@/lib/types';
import { whereSoundGoes } from '@/lib/voices';

const BARS = 32;

interface MicButtonProps {
    /** What's going on in this chat. */
    step?: Dictation['step'];
    onStart: () => void;
}

/** Starts listening, and is where the way to finish it is too. */
export function MicButton({ step, onStart }: MicButtonProps) {
    if (step === 'recording') {
        return (
            <Button
                variant="secondary"
                size="icon"
                aria-label="Finish speaking"
                onClick={finishDictation}
            >
                <CheckIcon />
            </Button>
        );
    }

    return (
        <Button
            variant="ghost"
            size="icon"
            aria-label="Speak"
            className="text-muted-foreground"
            disabled={step === 'asking' || step === 'writing'}
            onClick={onStart}
        >
            <MicIcon />
        </Button>
    );
}

/** What happens to what they say, above the text it ends up in. */
export function DictationLine({ dictation }: { dictation: Dictation }) {
    const { step, listener, levels, seconds, problem, canRetry, inSettings } = dictation;

    if (step === 'notice') {
        return <Notice listener={listener} />;
    }

    // The first level takes a moment, and a browser that listens by itself never says...
    const isMeasured = levels.length > 0 || (listener !== undefined && seconds === 0);

    return (
        <div className="flex min-h-8 items-center gap-2 px-1.5 pt-1 pb-1.5 text-body-sm text-muted-foreground">
            {step === 'recording' && (
                <>
                    <span className={isMeasured ? 'sr-only' : undefined} role="status">
                        Listening
                    </span>
                    {isMeasured && <Levels levels={levels} />}
                    <time className="ml-auto tabular-nums">{clock(seconds)}</time>
                </>
            )}
            {(step === 'asking' || step === 'writing') && (
                <p role="status" className="flex min-w-0 flex-1 items-center gap-2">
                    <Spinner className="size-3.5" />
                    {step === 'asking' ? 'Waiting for the microphone' : 'Writing it down'}
                </p>
            )}
            {step === 'problem' && (
                <>
                    <p role="alert" className="min-w-0 flex-1 wrap-anywhere text-foreground">
                        {problem}{' '}
                        {inSettings && (
                            <Link href="/settings/voice" className="text-link hover:underline">
                                Open Settings
                            </Link>
                        )}
                    </p>
                    {canRetry && (
                        <Button variant="secondary" size="sm" onClick={retryDictation}>
                            Try again
                        </Button>
                    )}
                </>
            )}
            <button
                type="button"
                aria-label={step === 'problem' ? 'Dismiss' : 'Cancel speaking'}
                className="relative grid size-6 shrink-0 place-items-center rounded-md outline-none after:absolute after:-inset-2 hover:text-foreground focus-visible:ring-2 focus-visible:ring-ring"
                onClick={cancelDictation}
            >
                <XIcon className="size-3.5" />
            </button>
        </div>
    );
}

/** How loud it was in the last few seconds, so people see that they're heard. */
function Levels({ levels }: { levels: number[] }) {
    return (
        <span aria-hidden="true" className="flex h-5 min-w-0 flex-1 items-center gap-0.5">
            {Array.from({ length: BARS }, (_, index) => (
                <span
                    // They stay where they are, and only change their height...
                    key={index}
                    className="w-0.75 rounded-full bg-primary data-quiet:bg-border"
                    data-quiet={index < BARS - levels.length || undefined}
                    style={{ height: `${barHeight(levels[levels.length - BARS + index] ?? 0)}%` }}
                />
            ))}
        </span>
    );
}

/** Says where someone's voice goes, before it goes there for the first time. */
function Notice({ listener }: { listener?: Listener }) {
    return (
        <AlertDialog open onOpenChange={(open) => !open && cancelDictation()}>
            <AlertDialogContent>
                <AlertDialogHeader>
                    <AlertDialogTitle>Where your voice goes</AlertDialogTitle>
                    <AlertDialogDescription>{whereSoundGoes(listener)}</AlertDialogDescription>
                </AlertDialogHeader>
                <AlertDialogFooter>
                    <AlertDialogCancel>Cancel</AlertDialogCancel>
                    <AlertDialogAction onClick={agreeToListen}>Start speaking</AlertDialogAction>
                </AlertDialogFooter>
            </AlertDialogContent>
        </AlertDialog>
    );
}
