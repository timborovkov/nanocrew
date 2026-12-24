import { http, HttpResponseError } from '@inertiajs/core';
import { useSyncExternalStore } from 'react';

import { changeDraft } from '@/lib/drafts';
import { keep, kept } from '@/lib/kept';
import { keepMentions } from '@/lib/mentions';
import { recognise } from '@/lib/recognition';
import { record } from '@/lib/recorder';
import type { Recording } from '@/lib/recorder';
import { insertWords, isSilence, wayToListen } from '@/lib/speech';
import type { Browser } from '@/lib/speech';
import type { Listener, Voice } from '@/lib/types';

/** Someone speaking into one chat. There's one microphone, so only one at a time. */
export interface Dictation {
    chat: string;
    step: 'notice' | 'asking' | 'recording' | 'writing' | 'problem';
    /** Who gets the sound. Without one it's the browser. */
    listener?: Listener;
    /** How loud it was lately, the latest last. A browser that listens by itself doesn't say. */
    levels: number[];
    seconds: number;
    problem?: string;
    /** Whether the recording is still here to try again. */
    canRetry: boolean;
    /** Whether Settings has a way out. */
    inSettings: boolean;
}

/** What's behind it, which nobody sees. */
interface Session {
    ear?: { finish: () => void; cancel: () => void };
    recording?: Recording;
    request?: AbortController;
}

const LEVELS = 32;
/** Whether they know that this browser may send sound to its maker. */
const TOLD = 'voice-browser-told';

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

let dictation: Dictation | undefined;
let session: Session = {};
/** Where they agreed that their voice goes, until the server knows and says so itself. */
let agreed: string | undefined;
const listeners = new Set<() => void>();
/** The message boxes on screen, by their chat. */
const boxes = new Map<string, (words: string) => void>();

function show(next: Dictation | undefined): void {
    dictation = next;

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

/** What's going on in any chat. */
export function useDictation(): Dictation | undefined {
    return useSyncExternalStore(
        (listener) => {
            listeners.add(listener);

            return () => listeners.delete(listener);
        },
        () => dictation,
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
export function takeWords(chat: string, onWords: (words: string) => void): () => void {
    boxes.set(chat, onWords);

    return () => {
        boxes.delete(chat);

        if (dictation?.chat !== chat) {
            return;
        }

        if (dictation.step === 'recording') {
            finishDictation();
        } else if (dictation.step !== 'writing' && !canRetry()) {
            cancelDictation();
        }
    };
}

export function startDictation(chat: string, voice: Voice, browser = thisBrowser()): void {
    cancelDictation();

    const way = wayToListen(voice, browser);
    const listener = way === 'model' ? (voice.listener ?? undefined) : undefined;
    const base = {
        chat,
        listener,
        levels: [],
        seconds: 0,
        canRetry: false,
        inSettings: way === 'keyboard' || way === 'gone',
    };

    if (way === 'insecure' || way === 'keyboard' || way === 'gone') {
        show({ ...base, step: 'problem', problem: WHY_NOT[way] });
    } else if (knows(voice, listener)) {
        show({ ...base, step: 'asking' });
        void listen();
    } else {
        show({ ...base, step: 'notice' });
    }
}

/** Whether they know where their voice goes. */
function knows({ told }: Voice, listener: Listener | undefined): boolean {
    return listener ? told || agreed === listener.id : kept('localStorage', TOLD) === 'yes';
}

/** They've read where their voice goes, and want to go on. */
export function agreeToListen(): void {
    if (dictation?.step !== 'notice') {
        return;
    }

    if (dictation.listener) {
        agreed = dictation.listener.id;
    } else {
        keep('localStorage', TOLD, 'yes');
    }

    change({ step: 'asking' });
    void listen();
}

async function listen(): Promise<void> {
    const mine = session;
    const isMine = () => mine === session;
    const events = {
        onStart: () => isMine() && change({ step: 'recording' }),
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

                  if (isSilence(recording.loudest)) {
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
        change({ step: 'writing' });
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
    change({ step: 'writing', problem: undefined, canRetry: false });

    const form = new FormData();
    form.set('sound', recording.sound, 'speech');
    form.set('seconds', String(Math.max(1, Math.ceil(recording.seconds))));

    if (agreed) {
        form.set('told', agreed);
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
            fail(...whyNot(error));
        }
    }
}

/** What went wrong, whether trying again may help, and whether Settings may. */
function whyNot(error: unknown): [problem: string, canRetry: boolean, inSettings: boolean] {
    if (!(error instanceof HttpResponseError)) {
        return [UNREACHABLE, true, false];
    }

    const { status, data } = error.response;

    // The server only explains these two itself...
    if (status !== 409 && status !== 502) {
        const isSignedOut = status === 401 || status === 419;

        return [
            isSignedOut
                ? 'You were signed out. Sign in again in another tab, then try again.'
                : FAILED,
            true,
            false,
        ];
    }

    return [reasonIn(data) ?? FAILED, status === 502, status === 409];
}

function reasonIn(data: string): string | undefined {
    try {
        return (JSON.parse(data) as { message?: string }).message;
    } catch {
        return undefined;
    }
}

function fail(problem: string, canTryAgain = false, inSettings = false): void {
    change({ step: 'problem', problem, canRetry: canTryAgain, inSettings, levels: [] });
}

/** Give the words to the chat they were said in, which may not be open any more. */
function deliver(words: string): void {
    const chat = dictation?.chat;

    session = {};
    show(undefined);

    if (chat === undefined) {
        return;
    }

    const box = boxes.get(chat);

    if (box) {
        box(words);
    } else {
        changeDraft(chat, ({ text, mentions }) => {
            const filled = insertWords(text, words);

            return {
                text: filled.text,
                mentions: keepMentions(mentions, text, filled.text, filled.cursor),
            };
        });
    }
}

/** Nothing someone said stays behind for the next person in this browser. */
export function forgetDictation(): void {
    cancelDictation();
    agreed = undefined;
    keep('localStorage', TOLD, '');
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
