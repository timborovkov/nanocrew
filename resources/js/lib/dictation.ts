import { http, HttpResponseError, router } from '@inertiajs/core';
import { useSyncExternalStore } from 'react';

import { keepQuiet, stopReading } from '@/lib/aloud';
import { changeDraft, readDraft } from '@/lib/drafts';
import { keep, kept } from '@/lib/kept';
import { keepMentions } from '@/lib/mentions';
import { recognise } from '@/lib/recognition';
import { record } from '@/lib/recorder';
import type { Recording } from '@/lib/recorder';
import { insertWords, isSilence, wayToListen } from '@/lib/speech';
import type { Browser } from '@/lib/speech';
import type { VoiceModel, Voice } from '@/lib/types';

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
/** Where someone last agreed that their voice goes, after who they are: a listener's ID, or this. */
const PLACE = 'voice-place';
const BROWSER = 'browser';

const WHY_NOT = {
    insecure:
        'Browsers only allow the microphone over HTTPS or on this computer itself. The microphone on your phone’s keyboard works here too.',
    keyboard:
        'Nothing here can turn your speech into text yet. Use the microphone on your keyboard, or connect a model that listens.',
    gone: 'The model you picked for dictation is gone. Pick another one.',
};
const NOTHING = 'Nothing was heard. Check that the microphone is on, and try again.';
const UNREACHABLE = 'That didn’t go through. Check your connection and try again.';
const FAILED = 'That didn’t work. Try again.';
const UNUSABLE = 'That recording couldn’t be used. Speak again, and keep it shorter.';
const SIGNED_OUT = 'You were signed out. Sign in again, your recording waits here.';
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

export function useDictation(): Dictation | undefined {
    return useSyncExternalStore(
        (listener) => {
            listeners.add(listener);

            return () => listeners.delete(listener);
        },
        currentDictation,
        () => undefined,
    );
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
        show({ ...base, step: 'problem', problem: WHY_NOT[way] });
    } else if (knows(person, voice, listener)) {
        rememberPlace(person, listener?.id ?? BROWSER);
        show({ ...base, step: 'asking' });
        void listen();
    } else {
        show({ ...base, step: 'notice' });
    }
}

/** Whether they know where their voice goes. The server knows what they agreed to on other devices. */
function knows(person: number, { told }: Voice, listener: VoiceModel | undefined): boolean {
    const place = lastPlace(person);

    return listener ? place === listener.id || (told && place !== BROWSER) : place === BROWSER;
}

function lastPlace(person: number | undefined): string | undefined {
    const [whose, place] = (kept('localStorage', PLACE) ?? '').split('\n');

    return whose === String(person) ? place : undefined;
}

function rememberPlace(person: number, place: string): void {
    keep('localStorage', PLACE, `${person}\n${place}`);
}

/** Settings said where their voice goes, so that's the last place they know of. */
export function learnPlace(person: number, { listens, listener, told }: Voice): void {
    if (listens === 'browser') {
        rememberPlace(person, BROWSER);
    } else if (listener && told) {
        rememberPlace(person, listener.id);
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

async function write(): Promise<void> {
    const mine = session;
    const { recording } = mine;

    if (!recording) {
        return;
    }

    mine.request = new AbortController();
    change({ problem: undefined, canRetry: false });

    if (dictation?.step !== 'writing') {
        advance('writing');
    }

    const form = new FormData();
    form.set('sound', recording.sound, 'speech');
    form.set('seconds', String(Math.max(1, Math.ceil(recording.seconds))));

    const place = lastPlace(mine.person);

    if (place && place !== BROWSER) {
        form.set('told', place);
    }

    try {
        const { data } = await http.getClient().request({
            method: 'post',
            url: '/dictation',
            data: form,
            headers: { Accept: 'application/json' },
            signal: mine.request.signal,
        });

        if (mine === session) {
            const { text } = JSON.parse(data) as { text: string };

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
                fail(...whyNot(error));
            }
        }
    }
}

/** Who would get the sound, if that's someone else than they were told. */
function whoListensNow(error: unknown): VoiceModel | undefined {
    return error instanceof HttpResponseError && error.response.status === 409
        ? readAnswer(error.response.data).listener
        : undefined;
}

/** What went wrong, whether trying again may help, and whether Settings may. */
function whyNot(error: unknown): [problem: string, canRetry: boolean, inSettings: boolean] {
    if (!(error instanceof HttpResponseError)) {
        return [UNREACHABLE, true, false];
    }

    const { status, data } = error.response;

    // It would only be refused again...
    if (status === 413 || status === 422) {
        return [UNUSABLE, false, false];
    }

    if (status === 401 || status === 419) {
        return [SIGNED_OUT, true, false];
    }

    const { message = FAILED, in_settings: inSettings = false } = readAnswer(data);

    return [message, true, inSettings];
}

interface Answer {
    message?: string;
    listener?: VoiceModel;
    /** Whether Settings has a way out. */
    in_settings?: boolean;
}

/** What the server says about it, if this comes from Nanocrew at all. */
function readAnswer(data: string): Answer {
    try {
        return JSON.parse(data) as Answer;
    } catch {
        return {};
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
    keep('localStorage', PLACE, '');
}

function thisBrowser(): Browser {
    const { userAgent, maxTouchPoints } = navigator;

    return {
        isSecure: window.isSecureContext,
        records: 'MediaRecorder' in window && 'mediaDevices' in navigator,
        recognises: 'SpeechRecognition' in window || 'webkitSpeechRecognition' in window,
        // An iPad says it's a Mac, but no Mac has a touch screen...
        isIPhone:
            /iPhone|iPad|iPod/.test(userAgent) ||
            (userAgent.includes('Macintosh') && maxTouchPoints > 1),
    };
}
