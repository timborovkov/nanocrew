import { router } from '@inertiajs/core';
import { useSyncExternalStore } from 'react';

import { currentReading, readByItself, stopReading, watchReading } from '@/lib/aloud';
import { cancelDictation } from '@/lib/dictation';
import type { Speaker } from '@/lib/dictation';
import { openSpeaker } from '@/lib/live-sound';
import type { Speaker as LiveSpeaker } from '@/lib/live-sound';
import { openTalk } from '@/lib/live-voice';
import type { Line, LiveTalk } from '@/lib/live-voice';
import { changeDraft } from '@/lib/drafts';
import { unlock } from '@/lib/player';
import { recognise } from '@/lib/recognition';
import { openMicrophone, recordTurn } from '@/lib/recorder';
import type { Ear, Microphone, Recording } from '@/lib/recorder';
import { insertWords, wayToListen } from '@/lib/speech';
import {
    BROWSER,
    knowsPlace,
    rememberPlace,
    thisBrowser,
    whoListensNow,
    whyNot,
    WHY_NO_EAR,
    writeDown,
} from '@/lib/transcribe';
import type { Live, LiveModel, Voice, VoiceModel } from '@/lib/types';

/** Someone talking with a nano. There's one microphone, so only one at a time. */
export interface VoiceChat {
    chat: string;
    /** Who they're talking to. */
    name: string;
    step: 'notice' | 'starting' | 'on';
    /** The model that listens and speaks at the same time. Without one it's the next two. */
    live?: LiveModel;
    /** What was said last in such a talk, because small talk isn't in the chat. */
    line?: Line;
    /** Who gets the sound. Without one it's the browser. */
    listener?: VoiceModel;
    /** Who gets the text of the answers. Without one it's the device. */
    speaker?: VoiceModel;
    isMuted: boolean;
    /** Whether they're speaking right now. */
    isHeard: boolean;
    /** Whether something they said is still being written down or sent. */
    isWriting: boolean;
    /** Whether they hear an answer. The microphone waits until that's over, except in a live talk. */
    isReading: boolean;
    /** How loud it was lately, the latest last. A browser that listens by itself doesn't say. */
    levels: number[];
    problem?: string;
}

/** What's behind it, which nobody sees. */
interface Session {
    chat: string;
    person: number;
    microphone?: Microphone;
    ear?: Ear;
    /** The open line of a live talk, and what plays the sound of it. */
    talk?: LiveTalk;
    speaker?: LiveSpeaker;
    /** The answers that are still to be read, by their keys. */
    answers: string[];
    /** The one that's read, or is about to be. */
    answer?: string;
    /** Where they've just read that the text goes. */
    told?: string;
    /** What they said is written down and sent one after the other, so it stays in order. */
    turns: Promise<void>;
    waiting: number;
    requests: AbortController;
    isWorking: boolean;
    /** When someone last said something. */
    lastAt: number;
    timer?: ReturnType<typeof setInterval>;
    stopWatching?: () => void;
    screen?: WakeLockSentinel;
}

const LEVELS = 32;
const LEVEL_EVERY = 100;
/** An open microphone nobody uses any more is closed after this long, in milliseconds. */
const NOBODY = 3 * 60_000;
/** While the nano works, they may just be waiting for it. */
const NOBODY_WHILE_WORKING = 15 * 60_000;

/** The end of an answer still echoes in the room for this long. */
const ECHO = 300;

const GONE = 'The model you picked for reading aloud is gone. Pick another one in Settings.';
const LIVE_GONE =
    'The model you picked for voice chat is gone. Pick another one in Settings, under Voice.';
const WHY_NO_LIVE =
    'Your browser can’t do this kind of voice chat here. It needs HTTPS and a recent browser.';
const MOVED =
    'Your voice goes somewhere else now, so the voice chat ended. Start it again to see where.';
const DEAF = 'Your browser doesn’t say when you’re done speaking, so voice chat doesn’t work here.';
const NO_START = 'Your browser didn’t start listening. Try again.';
const TAKEN = 'Something else took the microphone, so the voice chat ended.';
const ENDED = 'The voice chat ended, because nobody said anything for a while.';
const SIGNED_OUT = 'You were signed out, so the voice chat ended. Sign in again.';
const LEFT_UNSENT = 'You ended the voice chat before this was sent. Read it and send it.';
const NOT_SENT = 'This wasn’t sent. Check your connection and try again.';

let current: VoiceChat | undefined;
let session: Session | undefined;
const listeners = new Set<() => void>();

function show(next: VoiceChat | undefined): void {
    current = next;
    listeners.forEach((listener) => listener());
}

function change(changes: Partial<VoiceChat>): void {
    if (current) {
        show({ ...current, ...changes });
    }
}

export function currentVoiceChat(): VoiceChat | undefined {
    return current;
}

function subscribe(listener: () => void): () => void {
    listeners.add(listener);

    return () => void listeners.delete(listener);
}

/** The voice chat in this chat. */
export function useVoiceChat(chat: string): VoiceChat | undefined {
    return useSyncExternalStore(
        subscribe,
        () => (current?.chat === chat ? current : undefined),
        () => undefined,
    );
}

/** Call it in the tap, or a phone stays silent. */
export function startVoiceChat(
    { chat, name, person }: Speaker,
    voice: Voice,
    browser = thisBrowser(),
): void {
    endVoiceChat();
    cancelDictation();
    stopReading();
    unlock();

    if (voice.live.model || voice.live.gone) {
        startLive({ chat, name, person }, voice.live);

        return;
    }

    const way = wayToListen(voice, browser);

    if (way !== 'model' && way !== 'browser') {
        complain(chat, way === 'off' ? undefined : WHY_NO_EAR[way]);

        return;
    }

    if (voice.aloud.gone) {
        complain(chat, GONE);

        return;
    }

    const listener = way === 'model' ? (voice.listener ?? undefined) : undefined;
    const speaker = voice.aloud.speaker ?? undefined;
    const isKnown = knowsPlace(person, voice, listener) && (!speaker || voice.aloud.told);

    session = newSession(chat, person);
    show({ ...newChat(chat, name), step: isKnown ? 'starting' : 'notice', listener, speaker });

    if (isKnown) {
        void begin(session);
    }
}

function newSession(chat: string, person: number): Session {
    return {
        chat,
        person,
        answers: [],
        turns: Promise.resolve(),
        waiting: 0,
        requests: new AbortController(),
        isWorking: false,
        lastAt: performance.now(),
    };
}

function newChat(chat: string, name: string): Omit<VoiceChat, 'step'> {
    return {
        chat,
        name,
        isMuted: false,
        isHeard: false,
        isWriting: false,
        isReading: false,
        levels: [],
    };
}

function startLive({ chat, name, person }: Speaker, { model, gone, told }: Live): void {
    if (gone || !model) {
        complain(chat, LIVE_GONE);

        return;
    }

    if (!window.isSecureContext || !('AudioWorkletNode' in window)) {
        complain(chat, WHY_NO_LIVE);

        return;
    }

    session = newSession(chat, person);
    show({ ...newChat(chat, name), step: told ? 'starting' : 'notice', live: model });

    if (told) {
        void beginLive(session);
    }
}

/** Open the microphone and the line. The server says when it's over, also when nobody speaks any more. */
async function beginLive(mine: Session): Promise<void> {
    const isMine = () => mine === session;
    // Before anything that takes time, because it needs the tap...
    const speaker = openSpeaker(
        (isReading) => isMine() && change({ isReading, isHeard: !isReading && current?.isHeard }),
    );

    mine.speaker = speaker;

    const microphone = await openMicrophone(
        (problem) => isMine() && endVoiceChat(problem),
        () => isMine() && endVoiceChat(TAKEN),
    );

    if (!isMine() || !microphone) {
        microphone?.close();

        return;
    }

    mine.microphone = microphone;
    mine.talk = openTalk(
        { chat: mine.chat, told: mine.told, microphone, speaker },
        {
            onReady: () => isMine() && change({ step: 'on' }),
            onInterrupted: () => isMine() && change({ isHeard: true }),
            onLine: (line) =>
                isMine() && change({ line, isHeard: line.by_nano && current?.isHeard }),
            onEnd: (problem) => isMine() && endVoiceChat(problem),
        },
    );
    mine.timer = setInterval(() => isMine() && showLevel(microphone), LEVEL_EVERY);
    void keepScreenOn(mine);
}

function showLevel(microphone: Microphone): void {
    const level = microphone.level();

    if (current && !current.isMuted && level !== undefined) {
        change({ levels: [...current.levels.slice(1 - LEVELS), level] });
    }
}

/** They've read where their voice and the answers go, and want to go on. */
export function agreeToTalk(): void {
    if (session && current?.step === 'notice') {
        unlock();

        if (current.live) {
            session.told = current.live.id;
            change({ step: 'starting' });
            void beginLive(session);

            return;
        }

        rememberPlace(session.person, current.listener?.id ?? BROWSER);
        session.told = current.speaker?.id;
        change({ step: 'starting' });
        void begin(session);
    }
}

async function begin(mine: Session): Promise<void> {
    const isMine = () => mine === session;

    if (current?.listener) {
        const microphone = await openMicrophone(
            (problem) => isMine() && endVoiceChat(problem),
            () => isMine() && endVoiceChat(TAKEN),
        );

        if (!isMine()) {
            // They gave up while the browser was still asking...
            microphone?.close();
        }

        if (!isMine() || !microphone) {
            return;
        }

        mine.microphone = microphone;
    }

    mine.lastAt = performance.now();
    mine.timer = setInterval(() => isMine() && endIfNobodySpeaks(mine), 5000);
    mine.stopWatching = watchReading(() => isMine() && followReading(mine));
    change({ step: 'on' });
    listen(mine);
    void keepScreenOn(mine);
}

/** Or a phone locks itself while they talk, which ends it. */
async function keepScreenOn(mine: Session): Promise<void> {
    try {
        const lock = await navigator.wakeLock.request('screen');

        if (mine === session) {
            mine.screen = lock;
        } else {
            await lock.release();
        }
    } catch {
        // Not every browser can, and it's fine without...
    }
}

function endIfNobodySpeaks(mine: Session): void {
    const quietFor = performance.now() - mine.lastAt;
    const isBusy = current?.isReading || current?.isWriting || current?.isHeard;

    if (isBusy) {
        mine.lastAt = performance.now();
    } else if (quietFor > (mine.isWorking ? NOBODY_WHILE_WORKING : NOBODY)) {
        endVoiceChat(ENDED);
    }
}

/** Wait for them to say something, unless there's something to hear. */
function listen(mine: Session): void {
    if (mine !== session || mine.ear || !current || current.isMuted || current.isReading) {
        return;
    }

    const isMine = () => mine === session;
    const events = {
        onLevel: (level: number) =>
            isMine() && change({ levels: [...(current?.levels ?? []).slice(1 - LEVELS), level] }),
        onSpeaking: () => isMine() && beginToHear(mine),
    };

    mine.microphone?.mute(false);

    try {
        mine.ear = mine.microphone
            ? recordTurn(mine.microphone, {
                  ...events,
                  onDeaf: () => isMine() && endVoiceChat(DEAF),
                  onDone: (recording) => isMine() && hear(mine, recording),
              })
            : recognise({
                  ...events,
                  onStart: () => undefined,
                  onSecond: () => undefined,
                  onProblem: (problem) => isMine() && endVoiceChat(problem),
                  onDone: (words) => isMine() && hear(mine, words),
              });
    } catch {
        endVoiceChat(NO_START);
    }
}

function stopListening(mine: Session): void {
    mine.ear?.cancel();
    mine.ear = undefined;
    mine.microphone?.mute(true);
    change({ isHeard: false, levels: [] });
}

function beginToHear(mine: Session): void {
    mine.lastAt = performance.now();
    change({ isHeard: true, problem: undefined });

    // Nobody has heard that one yet, so it can wait until they're done...
    if (mine.answer !== undefined && !current?.isReading) {
        mine.answers.unshift(mine.answer);
        mine.answer = undefined;
        stopReading();
    }
}

/** They've said something, and go on listening while that's written down. */
function hear(mine: Session, said: Recording | string): void {
    mine.ear = undefined;
    mine.lastAt = performance.now();
    change({ isHeard: false });
    mine.microphone?.mute(current?.isMuted ?? true);
    listen(mine);

    if (said === '') {
        readNext(mine);

        return;
    }

    mine.waiting += 1;
    change({ isWriting: true });
    mine.turns = mine.turns
        .then(() => pass(mine, said))
        .finally(() => {
            mine.waiting -= 1;

            if (mine === session) {
                change({ isWriting: mine.waiting > 0 });
                readNext(mine);
            }
        });
}

/** Write it down, and send it to the nano. */
async function pass(mine: Session, said: Recording | string): Promise<void> {
    let words: string;

    if (mine.requests.signal.aborted) {
        return;
    }

    try {
        words =
            typeof said === 'string'
                ? said
                : await writeDown(said, mine.person, mine.requests.signal);
    } catch (error) {
        if (mine === session) {
            giveUpOn(error);
        }

        return;
    }

    if (!words) {
        return;
    }

    if (mine !== session) {
        // They ended it right after they spoke, so it's theirs to send...
        returnWords(mine.chat, words, LEFT_UNSENT);

        return;
    }

    // It works on it from now on, whatever the page says...
    mine.isWorking = true;

    const problem = await send(mine.chat, words);

    if (problem) {
        if (mine === session) {
            endVoiceChat();
        }

        returnWords(mine.chat, words, problem);
    }
}

/** Put what they said in the message box. */
function returnWords(chat: string, words: string, problem: string): void {
    changeDraft(chat, ({ text }) => ({ text: insertWords(text, words).text, problem }));
}

function giveUpOn(error: unknown): void {
    const { problem, inSettings, isSignedOut, isLanguage } = whyNot(error);

    if (whoListensNow(error)) {
        router.reload({ only: ['voice'] });
        endVoiceChat(MOVED);
    } else if (isSignedOut) {
        endVoiceChat(SIGNED_OUT);
    } else if (inSettings && !isLanguage) {
        endVoiceChat(problem);
    } else {
        change({ problem });
    }
}

/** What went wrong, if something did. */
function send(chat: string, words: string): Promise<string | undefined> {
    return new Promise((resolve) => {
        router.post(
            `${chat}/messages`,
            { message: words, spoken: true },
            {
                async: true,
                preserveScroll: true,
                preserveState: true,
                onSuccess: ({ component }) =>
                    resolve(component.startsWith('Auth/') ? SIGNED_OUT : undefined),
                onError: (errors) => resolve(Object.values(errors)[0] ?? NOT_SENT),
                onHttpException: () => {
                    resolve(NOT_SENT);

                    return false;
                },
                onNetworkError: () => {
                    resolve(NOT_SENT);

                    return false;
                },
                onCancel: () => resolve(NOT_SENT),
                // The server took it, but this page is from an older version of the app...
                onFinish: () => resolve(undefined),
            },
        );
    });
}

/** Read what the nano just said, as soon as they aren't speaking. */
export function sayAnswers(chat: string, keys: string[]): void {
    // A live talk is told by the server...
    if (session && current?.chat === chat && current.step === 'on' && !current.live) {
        session.answers.push(...keys);
        readNext(session);
    }
}

function readNext(mine: Session): void {
    // One that failed says so beside its message...
    const isFree = [undefined, 'problem'].includes(currentReading()?.step);

    if (!current || !isFree || current.isHeard || mine.waiting > 0) {
        return;
    }

    const key = mine.answers.shift();

    if (key !== undefined) {
        mine.answer = key;
        readByItself({ place: current.chat, key, told: mine.told });
    }
}

/** The microphone would hear what's read too. */
function followReading(mine: Session): void {
    const step = currentReading()?.step;
    const isReading = step === 'playing' || step === 'paused';

    if (current && isReading !== current.isReading) {
        change({ isReading });
        mine.lastAt = performance.now();

        if (isReading) {
            stopListening(mine);
        } else {
            setTimeout(() => listen(mine), ECHO);
        }
    }

    if (step === undefined || step === 'problem') {
        mine.answer = undefined;
        // Whoever changed it isn't done yet...
        queueMicrotask(() => mine === session && readNext(mine));
    }
}

/** They've heard enough of this answer. */
export function interruptAnswer(): void {
    if (session?.talk) {
        session.talk.interrupt();
    } else if (session) {
        session.answers = [];
        stopReading();
    }
}

export function muteVoiceChat(isMuted: boolean): void {
    if (session && current?.step === 'on') {
        change({ isMuted });

        if (session.talk) {
            // It goes on hearing silence, so it knows that they're done...
            session.microphone?.mute(isMuted);
            change({ levels: [], isHeard: false });
        } else if (isMuted && current.isHeard) {
            // What they've said until now still counts...
            session.ear?.finish();
        } else if (isMuted) {
            stopListening(session);
        } else {
            session.lastAt = performance.now();
            listen(session);
        }
    }
}

/** Whether the nano is still busy with what they asked for. */
export function tellIsWorking(chat: string, isWorking: boolean): void {
    if (session && current?.chat === chat) {
        // They get time to answer once it's done...
        if (session.isWorking && !isWorking) {
            session.lastAt = performance.now();
        }

        session.isWorking = isWorking;
    }
}

/** Close the microphone. A problem is said above the message box. */
export function endVoiceChat(problem?: string): void {
    const chat = current?.chat;

    if (!session || chat === undefined) {
        return;
    }

    const { ear, talk, speaker, microphone, timer, stopWatching, screen } = session;

    session = undefined;
    clearInterval(timer);
    stopWatching?.();
    ear?.cancel();
    talk?.close();
    speaker?.close();
    microphone?.close();
    screen?.release().catch(() => undefined);
    stopReading();
    show(undefined);
    complain(chat, problem);
}

/** Nothing someone said stays behind for the next person in this browser. */
export function forgetVoiceChat(): void {
    session?.requests.abort();
    endVoiceChat();
}

function complain(chat: string, problem: string | undefined): void {
    if (problem) {
        changeDraft(chat, () => ({ problem }));
    }
}
