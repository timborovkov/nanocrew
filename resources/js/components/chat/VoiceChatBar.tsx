import { usePage } from '@inertiajs/react';
import { MicIcon, MicOffIcon, SquareIcon, XIcon } from 'lucide-react';
import { useEffect, useRef } from 'react';

import { Levels } from '@/components/chat/Dictation';
import OtherModels from '@/components/OtherModels';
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
import { isDictating, useDictation } from '@/lib/dictation';
import { useHearing } from '@/lib/listening';
import type { Line } from '@/lib/live-voice';
import type { Chat, SharedProps } from '@/lib/types';
import {
    agreeToTalk,
    endVoiceChat,
    interruptAnswer,
    muteVoiceChat,
    startVoiceChat,
} from '@/lib/voice-chat';
import type { VoiceChat } from '@/lib/voice-chat';
import { whereSoundGoes, whereTalkGoes, whereTextGoes } from '@/lib/voices';

/** Starts talking with a nano. Missing if they turned off speaking or listening. */
export function useTalking(chat: string, name: string): (() => void) | undefined {
    const { voice, userId } = usePage<SharedProps>().props;

    // What they're dictating would be lost...
    useDictation();

    if (!voice || !userId || isDictating()) {
        return undefined;
    }

    const isLive = voice.live.model !== null || voice.live.gone !== null;

    if (!isLive && (voice.listens === 'off' || voice.aloud.speaks === 'off')) {
        return undefined;
    }

    return () => startVoiceChat({ chat, name, person: userId }, voice);
}

interface Props {
    talk: VoiceChat;
    chat: Pick<Chat, 'entries' | 'working'>;
    /** Whether something in the chat waits for them to press a button. */
    needsAnswer: boolean;
}

/** Stands in place of the message box while they talk. */
export default function VoiceChatBar({ talk, chat, needsAnswer }: Props) {
    const { name, step, isMuted, isReading, levels, listener, live, line, problem } = talk;
    const end = useRef<HTMLButtonElement>(null);

    useHearing(talk.chat, chat);

    // The button they pressed is gone, and leaving the chat hangs up...
    useEffect(() => {
        end.current?.focus();

        return () => endVoiceChat();
    }, []);

    if (step === 'notice') {
        return <Notice talk={talk} />;
    }

    return (
        <section aria-label={`Voice chat with ${name}`} className="chat-column pb-3 md:pb-4">
            {problem && (
                <p role="alert" className="mb-2 px-1 text-body-sm wrap-anywhere">
                    {problem}
                </p>
            )}
            {line && <LastLine line={line} name={name} />}
            <div className="chat-box">
                <div className="flex min-h-10 items-center gap-2 pl-2">
                    <p
                        role="status"
                        className="flex min-w-0 flex-1 items-center gap-2 text-body text-muted-foreground"
                    >
                        {step === 'starting' && <Spinner className="size-3.5" />}
                        <span className="min-w-0">{saysNow(talk, chat.working, needsAnswer)}</span>
                    </p>
                    {(listener ?? live) && !isMuted && !isReading && (
                        <span className="flex">
                            <Levels levels={levels} bars={12} />
                        </span>
                    )}
                    <div className="ml-auto flex gap-1">
                        {isReading && (
                            <Button variant="secondary" onClick={interruptAnswer}>
                                <SquareIcon className="size-3 fill-current" />
                                Interrupt
                            </Button>
                        )}
                        <Button
                            variant="ghost"
                            size="icon"
                            aria-label="Mute"
                            aria-pressed={isMuted}
                            className="text-muted-foreground aria-pressed:bg-muted aria-pressed:text-foreground"
                            disabled={step === 'starting'}
                            onClick={() => muteVoiceChat(!isMuted)}
                        >
                            {isMuted ? <MicOffIcon /> : <MicIcon />}
                        </Button>
                        <Button
                            ref={end}
                            variant="secondary"
                            className="rounded-full"
                            onClick={() => endVoiceChat()}
                        >
                            <XIcon />
                            End
                        </Button>
                    </div>
                </div>
            </div>
        </section>
    );
}

/** What was said last. Small talk in a live talk is nowhere else. */
function LastLine({ line: { by_nano, text }, name }: { line: Line; name: string }) {
    return (
        <p className="mb-2 line-clamp-2 px-1 text-body-sm wrap-anywhere text-muted-foreground">
            <span className="font-medium text-foreground">{by_nano ? name : 'You'}</span> {text}
        </p>
    );
}

function saysNow(
    { name, step, live, line, isMuted, isHeard, isWriting, isReading }: VoiceChat,
    isWorking: boolean,
    needsAnswer: boolean,
): string {
    if (step === 'starting') {
        return live ? 'Connecting' : 'Waiting for the microphone';
    }

    if (isReading) {
        return `${name} is talking`;
    }

    if (isHeard) {
        return 'Listening';
    }

    if (isWriting) {
        return 'Writing down what you said';
    }

    if (needsAnswer) {
        return `${name} needs an answer in the chat above`;
    }

    if (isWorking) {
        return isMuted
            ? `${name} is working. You’re muted`
            : `${name} is working. You can add something`;
    }

    if (isMuted) {
        return 'You’re muted';
    }

    // Not after every sentence, because the last one is above...
    return live && line ? 'Just talk' : `Just talk. ${name} answers when you pause`;
}

/** Says where their voice and the answers go, before they go there for the first time. */
function Notice({ talk: { name, live, listener, speaker } }: { talk: VoiceChat }) {
    const cancel = useRef<HTMLButtonElement>(null);

    return (
        <AlertDialog open onOpenChange={(open) => !open && endVoiceChat()}>
            <AlertDialogContent initialFocus={cancel}>
                <AlertDialogHeader>
                    <AlertDialogTitle>Talk with {name}</AlertDialogTitle>
                    <AlertDialogDescription>
                        Your microphone stays on until you end it.
                        {live
                            ? ' You can interrupt.'
                            : ' What you say is sent as soon as you pause.'}
                    </AlertDialogDescription>
                </AlertDialogHeader>
                {live ? (
                    <p className="text-body-sm">{whereTalkGoes(live)}</p>
                ) : (
                    <div className="space-y-2 text-body-sm">
                        <p>
                            <span className="font-medium">What you say.</span>{' '}
                            {whereSoundGoes(listener)}
                        </p>
                        <p>
                            <span className="font-medium">What {name} says.</span>{' '}
                            {speaker
                                ? whereTextGoes(speaker)
                                : 'Your device reads it. That’s free and sends nothing.'}
                        </p>
                    </div>
                )}
                <OtherModels />
                <AlertDialogFooter>
                    <AlertDialogCancel ref={cancel}>Cancel</AlertDialogCancel>
                    <AlertDialogAction onClick={agreeToTalk}>Start talking</AlertDialogAction>
                </AlertDialogFooter>
            </AlertDialogContent>
        </AlertDialog>
    );
}
