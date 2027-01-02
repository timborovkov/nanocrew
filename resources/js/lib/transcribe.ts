import { http, HttpResponseError } from '@inertiajs/core';

import { keep, kept } from '@/lib/kept';
import type { Recording } from '@/lib/recorder';
import type { Browser } from '@/lib/speech';
import type { AddableLanguage, Voice, VoiceModel } from '@/lib/types';

/** Where someone last agreed that their voice goes, after who they are: a listener's ID, or this. */
const PLACE = 'voice-place';
export const BROWSER = 'browser';

/** Why nobody can listen here. */
export const WHY_NO_EAR = {
    insecure:
        'Browsers only allow the microphone over HTTPS or on this computer itself. The microphone on your phone’s keyboard works here too.',
    keyboard:
        'Nothing here can turn your speech into text yet. Use the microphone on your keyboard, or connect a model that listens.',
    gone: 'The model you picked for dictation is gone. Pick another one.',
};
const UNREACHABLE = 'That didn’t go through. Check your connection and try again.';
const FAILED = 'That didn’t work. Try again.';
const UNUSABLE = 'That recording couldn’t be used. Speak again, and keep it shorter.';
const SIGNED_OUT = 'You were signed out. Sign in again, your recording waits here.';

/** Whether they know where their voice goes. The server knows what they agreed to on other devices. */
export function knowsPlace(
    person: number,
    { told }: Voice,
    listener: VoiceModel | undefined,
): boolean {
    // It stays with Nanocrew, which they're using already...
    if (listener?.provider === null) {
        return true;
    }

    const place = lastPlace(person);

    return listener ? place === listener.id || (told && place !== BROWSER) : place === BROWSER;
}

function lastPlace(person: number | undefined): string | undefined {
    const [whose, place] = (kept('localStorage', PLACE) ?? '').split('\n');

    return whose === String(person) ? place : undefined;
}

export function rememberPlace(person: number, place: string): void {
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

export function forgetPlace(): void {
    keep('localStorage', PLACE, '');
}

/** Send a recording to whoever listens for this person, and get the words back. */
export async function writeDown(
    { sound, seconds }: Recording,
    person: number | undefined,
    signal: AbortSignal,
): Promise<string> {
    const form = new FormData();
    form.set('sound', sound, 'speech');
    form.set('seconds', String(Math.max(1, Math.ceil(seconds))));

    const place = lastPlace(person);

    if (place && place !== BROWSER) {
        form.set('told', place);
    }

    const { data } = await http.getClient().request({
        method: 'post',
        url: '/dictation',
        data: form,
        headers: { Accept: 'application/json' },
        signal,
    });

    const { text } = readAnswer(data);

    if (text === undefined) {
        throw new Error('this answer isn’t from Nanocrew');
    }

    return text;
}

/** Who would get the sound, if that's someone else than they were told. */
export function whoListensNow(error: unknown): VoiceModel | undefined {
    return error instanceof HttpResponseError && error.response.status === 409
        ? readAnswer(error.response.data).listener
        : undefined;
}

/** What went wrong, and what may help. */
export function whyNot(error: unknown): {
    problem: string;
    canRetry: boolean;
    /** Whether Settings has a way out. */
    inSettings: boolean;
    /** Whether nobody can be heard until they've signed in again. */
    isSignedOut: boolean;
    /** Whether it's a language the server can't write down. The next words may be in another one. */
    isLanguage: boolean;
    /** The language that would help, if it's up to them to add it. */
    language?: AddableLanguage;
} {
    const no = { canRetry: true, inSettings: false, isSignedOut: false, isLanguage: false };

    if (!(error instanceof HttpResponseError)) {
        return { ...no, problem: UNREACHABLE };
    }

    const { status, data } = error.response;

    // It would only be refused again...
    if (status === 413 || status === 422) {
        return { ...no, problem: UNUSABLE, canRetry: false };
    }

    if (status === 401 || status === 419) {
        return { ...no, problem: SIGNED_OUT, isSignedOut: true };
    }

    const { message = FAILED, in_settings: inSettings = false, language } = readAnswer(data);

    return {
        ...no,
        problem: message,
        inSettings,
        isLanguage: language !== undefined,
        language: language ?? undefined,
    };
}

interface Answer {
    text?: string;
    message?: string;
    listener?: VoiceModel;
    /** Whether Settings has a way out. */
    in_settings?: boolean;
    /** There if it's about the language, and empty if they can't add it. */
    language?: AddableLanguage | null;
}

/** What the server says about it, if this comes from Nanocrew at all. */
function readAnswer(data: string): Answer {
    try {
        return JSON.parse(data) as Answer;
    } catch {
        return {};
    }
}

export function thisBrowser(): Browser {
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
