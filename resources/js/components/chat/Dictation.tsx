import { Link } from '@inertiajs/react';
import { CheckIcon, MicIcon, XIcon } from 'lucide-react';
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
    addLanguage,
    agreeToListen,
    decline,
    finishDictation,
    retryDictation,
} from '@/lib/dictation';
import type { Dictation } from '@/lib/dictation';
import { SPEAK } from '@/lib/speaking';
import { barHeight, clock } from '@/lib/speech';
import type { VoiceModel } from '@/lib/types';
import { whereSoundGoes } from '@/lib/voices';

const BARS = 32;
const LINE =
    'flex min-h-8 items-center gap-2 px-1.5 pt-1 pb-1.5 text-body-sm text-muted-foreground';

/** What the message box knows about speaking. */
interface Props {
    /** What's going on in this chat. */
    dictation?: Dictation;
    /** Who they spoke to in another chat, while that's still being written down. */
    elsewhere?: string;
    /** Whether there's something that a new recording would replace. */
    isBusy: boolean;
    /** The model that writes it down, or their browser or this server. */
    writer?: string;
    /** Missing if they turned it off. */
    start?: () => void;
    cancel: () => void;
}

/** Starts listening, and is where the way to finish it is too. */
export function MicButton({ dictation, isBusy, writer, start }: Props) {
    if (!start) {
        return null;
    }

    if (dictation?.step === 'recording') {
        return (
            <Button
                variant="secondary"
                size="icon"
                aria-label="Finish speaking"
                className="rounded-full"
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
            aria-label={SPEAK}
            title={writer ? `${writer} writes down what you say` : undefined}
            className="text-muted-foreground aria-disabled:opacity-50"
            disabled={isBusy}
            // It becomes the way to finish, for whoever is on it with the keyboard...
            focusableWhenDisabled
            onClick={start}
        >
            <MicIcon />
        </Button>
    );
}

const STEPS: Partial<Record<Dictation['step'], string>> = {
    asking: 'Waiting for the microphone',
    recording: 'Listening',
    writing: 'Writing it down',
};

/** Names the model, because nobody has to pick one, so they may wonder which it is. */
function saysNow({ step, listener }: Dictation): string | undefined {
    if (step !== 'writing' || !listener) {
        return STEPS[step];
    }

    return listener.provider
        ? `${listener.name} is writing it down`
        : 'Writing it down on this server';
}

/** Says what's going on to a screen reader, which only hears what changes in a place it already knows. */
export function DictationStatus({ dictation }: Props) {
    return (
        <p role="status" className="sr-only">
            {dictation && STEPS[dictation.step]}
        </p>
    );
}

/** What happens to what they say, above the text it ends up in. */
export function DictationLine({ dictation, elsewhere, cancel }: Props) {
    if (elsewhere !== undefined) {
        return (
            <p role="status" className={LINE}>
                <Spinner className="size-3.5" />
                <span className="min-w-0 truncate">Writing down what you said to {elsewhere}</span>
            </p>
        );
    }

    if (!dictation) {
        return null;
    }

    const { step, listener, levels, seconds, canRetry } = dictation;

    if (step === 'notice') {
        return <Notice listener={listener} isMoved={canRetry} />;
    }

    // The first level takes a moment, and a browser that listens by itself never says...
    const isMeasured = levels.length > 0 || (listener !== undefined && seconds === 0);

    return (
        <div className={LINE}>
            {step === 'recording' && (
                <>
                    {isMeasured ? (
                        <Levels levels={levels} />
                    ) : (
                        <span aria-hidden="true">{STEPS.recording}</span>
                    )}
                    <time className="ml-auto tabular-nums">{clock(seconds)}</time>
                </>
            )}
            {(step === 'asking' || step === 'writing') && (
                <p aria-hidden="true" className="flex min-w-0 flex-1 items-center gap-2">
                    <Spinner className="size-3.5" />
                    {saysNow(dictation)}
                </p>
            )}
            {step === 'problem' && <WhatWentWrong {...dictation} />}
            <button
                type="button"
                aria-label={step === 'problem' ? 'Dismiss' : 'Cancel speaking'}
                className="relative grid size-6 shrink-0 place-items-center rounded-md outline-none after:absolute after:-inset-2 hover:text-foreground focus-visible:ring-2 focus-visible:ring-ring"
                onClick={cancel}
            >
                <XIcon className="size-3.5" />
            </button>
        </div>
    );
}

/** What went wrong, and what they can do about it right here. */
function WhatWentWrong({ problem, canRetry, inSettings, language }: Dictation) {
    return (
        <>
            <p role="alert" className="min-w-0 flex-1 wrap-anywhere text-foreground">
                {problem}{' '}
                {inSettings && !language && (
                    <Link href="/settings/voice" className="text-link hover:underline">
                        Open Settings
                    </Link>
                )}
            </p>
            {language && (
                <Button variant="secondary" size="sm" onClick={addLanguage}>
                    Add {language.name}
                </Button>
            )}
            {canRetry && !language && (
                <Button variant="secondary" size="sm" onClick={retryDictation}>
                    Try again
                </Button>
            )}
        </>
    );
}

/** How loud it was in the last few seconds, so people see that they're heard. */
export function Levels({ levels, bars = BARS }: { levels: number[]; bars?: number }) {
    return (
        <span aria-hidden="true" className="flex h-5 min-w-0 flex-1 items-center gap-0.5">
            {Array.from({ length: bars }, (_, index) => (
                <span
                    // They stay where they are, and only change their height...
                    key={index}
                    className="w-0.75 rounded-full bg-foreground data-quiet:bg-border"
                    data-quiet={index < bars - levels.length || undefined}
                    style={{ height: `${barHeight(levels[levels.length - bars + index] ?? 0)}%` }}
                />
            ))}
        </span>
    );
}

/** Says where someone's voice goes, before it goes there for the first time. */
function Notice({ listener, isMoved }: { listener?: VoiceModel; isMoved: boolean }) {
    const cancel = useRef<HTMLButtonElement>(null);

    return (
        <AlertDialog open onOpenChange={(open) => !open && decline()}>
            <AlertDialogContent initialFocus={cancel}>
                <AlertDialogHeader>
                    <AlertDialogTitle>
                        {isMoved ? 'Your voice goes somewhere else now' : 'Where your voice goes'}
                    </AlertDialogTitle>
                    <AlertDialogDescription>
                        {isMoved && 'What you just said wasn’t sent yet. '}
                        {whereSoundGoes(listener)}
                    </AlertDialogDescription>
                </AlertDialogHeader>
                <OtherModels />
                <AlertDialogFooter>
                    <AlertDialogCancel ref={cancel}>
                        {isMoved ? 'Not now' : 'Cancel'}
                    </AlertDialogCancel>
                    <AlertDialogAction onClick={agreeToListen}>
                        {isMoved ? 'Send it there' : 'Start speaking'}
                    </AlertDialogAction>
                </AlertDialogFooter>
            </AlertDialogContent>
        </AlertDialog>
    );
}
