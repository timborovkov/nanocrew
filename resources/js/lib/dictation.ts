import { router } from '@inertiajs/core';
import { useSyncExternalStore } from 'react';

import { keepQuiet, stopReading } from '@/lib/aloud';
import { changeDraft, readDraft } from '@/lib/drafts';
import { keepMentions } from '@/lib/mentions';
import { recognise } from '@/lib/recognition';
import { record } from '@/lib/recorder';
import type { Recording } from '@/lib/recorder';
import { inBackground, orSay } from '@/lib/saves';
import { insertWords, isSilence, wayToListen } from '@/lib/speech';
import {
    BROWSER,
    forgetPlace,
    knowsPlace,
    rememberPlace,
    thisBrowser,
    whoListensNow,
    whyNot,
    WHY_NO_EAR,
    writeDown,
} from '@/lib/transcribe';
import type { AddableLanguage, VoiceModel, Voice } from '@/lib/types';

/** Someone speaking into one chat. There's one microphone, so only one at a time. */
export interface Dictation {
    chat: string;
    /** Who they're speaking to. */
    name: string;
    /** Whether that chat is on screen. */
    isOpen: boolean;
    step: 'notice' | 'asking' | 'recording' | 'writing' | 'problem';
    /** Who gets the sound. Without one it's the browser. */
    listener?: VoiceModel;
    /** How loud it was lately, the latest last. A browser that listens by itself doesn't say. */
    levels: number[];
    seconds: number;
    problem?: string;
    /** Whether the recording is still here to try again. */
    canRetry: boolean;
    /** Whether Settings has a way out. */
    inSettings: boolean;
    /** The language they spoke, if that's what's missing and they can add it. */
    language?: AddableLanguage;
}

/** Where someone speaks, and who they are. */
export interface Speaker {
    chat: string;
    name: string;
    person: number;
}

/** What's behind it, which nobody sees. */
interface Session {
    person?: number;
    /** Whether the words should have been sent right away. */
    sendsAtOnce?: boolean;
    /** What was in the box when they started to speak or were done with it. */
    text?: string;
    ear?: { finish: () => void; cancel: () => void };
    recording?: Recording;
    request?: AbortController;
}

const LEVELS = 32;
const NOTHING = 'Nothing was heard. Check that the microphone is on, and try again.';
const NOT_SENT = 'What you said wasn’t sent anywhere yet.';
const LEFT_UNSENT = 'You left before this was sent. Read it and send it.';

let dictation: Dictation | undefined;
let session: Session = {};
const listeners = new Set<() => void>();
/** The message boxes on screen, by their chat. */
const boxes = new Map<string, TakeWords>();

/** `isTyping` says they've typed since they were done speaking, so it's not up to the words to send that. */
type TakeWords = (words: string, isTyping: boolean) => void;

function show(next: Dictation | undefined): void {
    dictation = next;
    keepQuiet(next?.step === 'asking' || next?.step === 'recording');

    // Closing the tab would lose what they said...
    if (isDictating()) {
        window.addEventListener('beforeunload', warn);
    } else {
        window.removeEventListener('beforeunload', warn);
    }

    listeners.forEach((listener) => listener());
}

function warn(event: BeforeUnloadEvent): void {
    event.preventDefault();
}

function change(changes: Partial<Dictation>): void {
    if (dictation) {
        show({ ...dictation, ...changes });
    }
}

function advance(step: 'recording' | 'writing'): void {
    session.text = dictation && readDraft(dictation.chat).text;
    change({ step });
}

/** What's going on in any chat. */
export function currentDictation(): Dictation | undefined {
    return dictation;
}

function subscribe(listener: () => void): () => void {
    listeners.add(listener);

    return () => listeners.delete(listener);
}

export function useDictation(): Dictation | undefined {
    return useSyncExternalStore(subscribe, currentDictation, () => undefined);
}

/** Whether someone is speaking, or their words are on their way. */
export function isDictating(): boolean {
    return ['asking', 'recording', 'writing'].includes(dictation?.step ?? '') || canRetry();
}

function canRetry(): boolean {
    return dictation?.canRetry ?? false;
}

/** Have a chat's message box take the words. Leaving the chat while speaking still writes them down. */
export function takeWords(chat: string, onWords: TakeWords): () => void {
    boxes.set(chat, onWords);
    setOpen(chat, true);

    return () => {
        boxes.delete(chat);
        setOpen(chat, false);

        if (dictation?.chat !== chat) {
            return;
        }

        if (dictation.step === 'recording') {
            finishDictation();
        } else if (canRetry()) {
            decline();
        } else if (dictation.step !== 'writing') {
            cancelDictation();
        }
    };
}

function setOpen(chat: string, isOpen: boolean): void {
    if (dictation?.chat === chat) {
        change({ isOpen });
    }
}

/** Does nothing while they speak somewhere else, or while what they said there isn't written down yet. */
export function startDictation(
    { chat, name, person }: Speaker,
    voice: Voice,
    browser = thisBrowser(),
): void {
    if (isDictating()) {
        return;
    }

    cancelDictation();
    // Or it would hear that too...
    stopReading();
    session = { person, sendsAtOnce: voice.sends_at_once };

    const way = wayToListen(voice, browser);
    const listener = way === 'model' ? (voice.listener ?? undefined) : undefined;
    const base = {
        chat,
        name,
        isOpen: boxes.has(chat),
        listener,
        levels: [],
        seconds: 0,
        canRetry: false,
        inSettings: way === 'keyboard' || way === 'gone',
    };

    if (way === 'insecure' || way === 'keyboard' || way === 'gone') {
        show({ ...base, step: 'problem', problem: WHY_NO_EAR[way] });
    } else if (knowsPlace(person, voice, listener)) {
        rememberPlace(person, listener?.id ?? BROWSER);
        show({ ...base, step: 'asking' });
        void listen();
    } else {
        show({ ...base, step: 'notice' });
    }
}

/** They've read where their voice goes, and want to go on. */
export function agreeToListen(): void {
    if (dictation?.step !== 'notice') {
        return;
    }

    if (session.person !== undefined) {
        rememberPlace(session.person, dictation.listener?.id ?? BROWSER);
    }

    if (session.recording) {
        void write();
    } else {
        change({ step: 'asking' });
        void listen();
    }
}

/** They've read where their voice goes, and don't want that. What they said already waits for them. */
export function decline(): void {
    if (dictation?.step !== 'notice') {
        return;
    }

    if (session.recording) {
        fail(NOT_SENT, true, true);
    } else {
        cancelDictation();
    }
}

async function listen(): Promise<void> {
    const mine = session;
    const isMine = () => mine === session;
    const events = {
        onStart: () => isMine() && advance('recording'),
        onLevel: (level: number) =>
            isMine() && change({ levels: [...(dictation?.levels ?? []).slice(1 - LEVELS), level] }),
        onSecond: (seconds: number) => isMine() && change({ seconds }),
        onProblem: (problem: string) => isMine() && fail(problem),
    };

    const ear = dictation?.listener
        ? await record({
              ...events,
              onDone: (recording) => {
                  if (!isMine()) {
                      return;
                  }

                  if (isSilence(recording.loudest, recording.seconds)) {
                      fail(NOTHING);
                  } else {
                      session.recording = recording;
                      void write();
                  }
              },
          })
        : recognise({
              ...events,
              onDone: (words) => isMine() && (words ? deliver(words) : fail(NOTHING)),
          });

    if (isMine()) {
        session.ear = ear;
    } else {
        // They gave up while the browser was still asking...
        ear?.cancel();
    }
}

/** Stop listening, and write down what they said. */
export function finishDictation(): void {
    if (dictation?.step === 'recording') {
        advance('writing');
        session.ear?.finish();
    }
}

/** Give up. Whatever was said is gone. */
export function cancelDictation(): void {
    const { ear, request } = session;

    session = {};
    ear?.cancel();
    request?.abort();
    show(undefined);
}

/** Send the same recording once more. */
export function retryDictation(): void {
    if (canRetry()) {
        void write();
    }
}

/** Add the language they spoke. What they said waits until it's there. */
export function addLanguage(): void {
    const { language } = dictation ?? {};
    const mine = session;

    if (!language) {
        return;
    }

    change({
        problem: `Adding ${language.name}. Try again in a moment.`,
        language: undefined,
        inSettings: false,
    });
    router.post(
        '/settings/voice/languages',
        { pack: language.pack },
        {
            ...inBackground,
            ...orSay((problem) => mine === session && change({ problem, language })),
        },
    );
}

async function write(): Promise<void> {
    const mine = session;
    const { recording } = mine;

    if (!recording) {
        return;
    }

    mine.request = new AbortController();
    change({ problem: undefined, canRetry: false, language: undefined });

    if (dictation?.step !== 'writing') {
        advance('writing');
    }

    try {
        const text = await writeDown(recording, mine.person, mine.request.signal);

        if (mine === session) {
            if (text) {
                deliver(text);
            } else {
                fail(NOTHING);
            }
        }
    } catch (error) {
        if (mine === session) {
            const listener = whoListensNow(error);

            if (listener) {
                // Nobody gets it before they've read that...
                change({ step: 'notice', listener, canRetry: true });
                router.reload({ only: ['voice'] });
            } else {
                const { problem, canRetry: again, inSettings, language } = whyNot(error);
                fail(problem, again, inSettings);
                change({ language });
            }
        }
    }
}

function fail(problem: string, canTryAgain = false, inSettings = false): void {
    change({ step: 'problem', problem, canRetry: canTryAgain, inSettings, levels: [] });
}

/** Give the words to the chat they were said in, which may not be open any more. */
function deliver(words: string): void {
    const chat = dictation?.chat;
    const { sendsAtOnce, text: before } = session;

    session = {};
    show(undefined);

    if (chat === undefined) {
        return;
    }

    const box = boxes.get(chat);

    if (box) {
        box(words, readDraft(chat).text !== before);
    } else {
        changeDraft(chat, ({ text, mentions }) => {
            const filled = insertWords(text, words);

            return {
                text: filled.text,
                mentions: keepMentions(mentions, text, filled.text, filled.cursor),
                ...(sendsAtOnce && { problem: LEFT_UNSENT }),
            };
        });
    }
}

/** Nothing someone said stays behind for the next person in this browser. */
export function forgetDictation(): void {
    cancelDictation();
    stopReading();
    forgetPlace();
}
