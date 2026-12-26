import { http, HttpResponseError, router } from '@inertiajs/core';
import { useSyncExternalStore } from 'react';

import { chooseVoice, deviceVoices, playSound, playWords, unlock } from '@/lib/player';
import type { End, Events, Track } from '@/lib/player';
import { inBackground, inTurn, orSay } from '@/lib/saves';
import type { Aloud, Said, VoiceModel } from '@/lib/types';

/** Something to hear. */
export interface Reading {
    /** Where it's from, such as `/nanos/1`. It stops when they leave that. */
    place: string;
    /** The key of the message, or the voice of a sample. */
    key: string;
    /** Set for a sample of a voice. Anything else is a message, which the server looks up itself. */
    sample?: { voice: string | null; onDevice: boolean };
    /** Who they've just read gets the text, if nobody asks them here. */
    told?: string;
}

/** One thing that's read aloud. There's only one at a time. */
export interface Playing extends Reading {
    step: 'notice' | 'loading' | 'playing' | 'paused' | 'problem';
    /** Who gets the text, while they read about that. */
    speaker?: VoiceModel;
    /** Whether it's someone else than before. */
    isMoved: boolean;
    problem?: string;
    /** Whether Settings has a way out. */
    inSettings: boolean;
}

/** What the server gives to play: words for the device itself, or sound in pieces. */
type Started = Words | { id: string; pieces: number };

interface Words {
    texts: string[];
    voice: string | null;
}

/** What's behind it, which nobody sees. */
interface Session {
    /** Who they've just read gets the text. */
    told?: string;
    /** Whether it began without a tap, so nothing pops up. */
    isByItself?: boolean;
    track?: Track;
    /** What the server keeps the sound under. */
    reading?: string;
}

/** Whoever comes back to more than this doesn't want to hear it all. */
const MOST_WAITING = 5;
const SAMPLE = 'Hello! This is how I sound when I read an answer to you. Shall we begin?';
const FAILED = 'Reading it aloud didn’t work. Try again.';
const UNREACHABLE = 'That didn’t go through. Check your connection and try again.';
const BLOCKED = 'Your browser only plays sound after a tap. Press play to hear this.';
const MOVED =
    'This wasn’t read aloud, because the text goes somewhere else now. Press play to see where.';
const NO_VOICE = 'This device has no voice of its own. Pick a model that reads aloud.';
const SIGNED_OUT = 'You were signed out. Sign in again to hear this.';

let playing: Playing | undefined;
let session: Session = {};
/** New answers that are read once nothing else is. */
let waiting: Reading[] = [];
/** Whether the microphone listens, which would hear it too. */
let isQuiet = false;
const listeners = new Set<() => void>();

function show(next: Playing | undefined): void {
    playing = next;
    listeners.forEach((listener) => listener());
}

function change(changes: Partial<Playing>): void {
    if (playing) {
        show({ ...playing, ...changes });
    }
}

export function currentReading(): Playing | undefined {
    return playing;
}

/** Hear about it when something else is read, or nothing any more. */
export function watchReading(listener: () => void): () => void {
    listeners.add(listener);

    return () => void listeners.delete(listener);
}

/** How this one is doing, or nothing while it isn't read. */
export function useAloud(place: string, key: string): Playing | undefined {
    return useSyncExternalStore(watchReading, () =>
        playing?.place === place && playing.key === key ? playing : undefined,
    );
}

/** Whether nothing can be read now. */
export function useQuiet(): boolean {
    return useSyncExternalStore(watchReading, () => isQuiet);
}

/** Read nothing while the microphone listens. An answer that comes in meanwhile is read afterwards. */
export function keepQuiet(shouldBeQuiet: boolean): void {
    if (shouldBeQuiet === isQuiet) {
        return;
    }

    isQuiet = shouldBeQuiet;
    listeners.forEach((listener) => listener());

    if (isQuiet) {
        stopReading();
    } else {
        readNext();
    }
}

/** Where this can be read aloud from. Until it's saved, the server doesn't have it. */
export function readableIn(place: string | undefined, { at, text }: Said): string | undefined {
    return at && text ? place : undefined;
}

/** Read this instead of whatever is read now. Call it in the tap, or a phone stays silent. */
export function readAloud(reading: Reading, { told, speaker }: Aloud): void {
    if (isQuiet) {
        return;
    }

    stopReading();
    unlock();

    if (speaker && !told && !reading.sample) {
        show({ ...reading, step: 'notice', speaker, isMoved: false, inSettings: false });

        return;
    }

    // Where a sample can be heard, it says who gets the text...
    session.told = reading.sample ? speaker?.id : undefined;
    begin(reading);
}

/** Read what just came in, after whatever is read now. */
export function readByItself(reading: Reading): void {
    waiting = [...waiting, reading].slice(-MOST_WAITING);
    readNext();
}

function readNext(): void {
    const [next, ...others] = waiting;

    if (!next || isQuiet || (playing && playing.step !== 'problem')) {
        return;
    }

    close();
    waiting = others;
    session.isByItself = true;
    session.told = next.told;
    begin(next);
}

/** They've read who gets the text, and want to go on. */
export function agreeToRead(): void {
    if (playing?.step === 'notice') {
        unlock();
        session.told = playing.speaker?.id;
        begin(playing);
    }
}

/** They've read who gets the text, and want their device to read from now on. */
export function readOnDevice(): void {
    if (playing?.step !== 'notice') {
        return;
    }

    const mine = session;

    unlock();
    change({ step: 'loading', speaker: undefined });
    inTurn((done) =>
        router.patch(
            '/settings/voice',
            { speaks: 'device' },
            {
                ...inBackground,
                ...orSay((problem) => mine === session && fail(problem)),
                onSuccess: () => {
                    if (mine === session && playing) {
                        begin(playing);
                    }
                },
                onFinish: done,
            },
        ),
    );
}

export function pauseReading(): void {
    if (playing?.step === 'playing') {
        session.track?.pause();
        change({ step: 'paused' });
    }
}

export function resumeReading(): void {
    if (playing?.step === 'paused') {
        change({ step: 'playing' });
        session.track?.resume();
    }
}

/** Stop, and forget what would come after it. */
export function stopReading(): void {
    waiting = [];
    close();
}

function close(): void {
    const { track, reading } = session;

    session = {};
    track?.stop();

    if (playing) {
        show(undefined);
    }

    if (reading) {
        // It's gone after a while anyway...
        ask('delete', `/readings/${reading}`).catch(() => undefined);
    }
}

/** Stop once they leave the place that it's from. */
export function stopReadingIn(place: string): void {
    waiting = waiting.filter((reading) => reading.place !== place);

    if (playing?.place === place) {
        stopReading();
    }
}

function begin({ place, key, sample }: Reading): void {
    show({ place, key, sample, step: 'loading', isMoved: false, inSettings: false });
    void play(session, { place, key, sample });
}

async function play(mine: Session, { place, key, sample }: Reading): Promise<void> {
    if (sample?.onDevice) {
        await readTexts(mine, { texts: [SAMPLE], voice: sample.voice });

        return;
    }

    const { told, isByItself } = mine;

    try {
        const answer = sample
            ? await ask('post', '/settings/voice/sample', { voice: sample.voice, told })
            : await ask('post', `${place}/readings`, { key, told });
        const started = JSON.parse(answer) as Started;

        if (told) {
            // The page doesn't know yet that they agreed, and would ask again...
            router.reload({ only: ['voice'] });
        }

        if (mine === session) {
            await ('texts' in started ? readTexts(mine, started) : readPieces(mine, started));
        } else if ('id' in started) {
            // They stopped it before it began...
            await ask('delete', `/readings/${started.id}`);
        }
    } catch (error) {
        if (mine !== session) {
            return;
        }

        const { speaker, message = FAILED, in_settings: inSettings } = whyNot(error);

        if (!speaker) {
            fail(message, inSettings);
        } else if (isByItself) {
            fail(MOVED);
        } else {
            // Nobody gets it before they've read that...
            change({ step: 'notice', speaker, isMoved: true });
            router.reload({ only: ['voice'] });
        }
    }
}

async function readTexts(mine: Session, { texts, voice }: Words): Promise<void> {
    const chosen = chooseVoice(await deviceVoices(), voice, navigator.language);

    if (chosen) {
        await readAll(
            mine,
            texts.map((text) => (events) => playWords(text, chosen, events)),
        );
    } else if (mine === session) {
        fail(NO_VOICE, true);
    }
}

async function readPieces(
    mine: Session,
    { id, pieces }: { id: string; pieces: number },
): Promise<void> {
    const at = (index: number) => `/readings/${id}/${index}`;

    mine.reading = id;
    await readAll(
        mine,
        Array.from({ length: pieces }, (_, index) => (events) => playSound(at(index), events)),
        // A player doesn't say why it failed, but the server still knows...
        (index) => ask('get', at(index)),
    );
}

/** One after the other, until something goes wrong or they stop it. */
async function readAll(
    mine: Session,
    pieces: ((events: Events) => Track)[],
    askWhy?: (index: number) => Promise<unknown>,
): Promise<void> {
    async function playFrom(index: number): Promise<void> {
        const start = pieces[index];

        if (mine !== session) {
            return;
        }

        if (!start) {
            close();
            readNext();
            return;
        }

        const end = await new Promise<End>((resolve) => {
            mine.track = start({ onStart: () => started(mine), onEnd: resolve });
        });

        if (mine !== session) {
            return;
        }

        if (end !== 'ended') {
            await (end === 'failed' && askWhy?.(index));

            if (mine === session) {
                fail(end === 'blocked' ? BLOCKED : FAILED);
            }

            return;
        }

        return playFrom(index + 1);
    }

    return playFrom(0);
}

function started(mine: Session): void {
    if (mine === session && playing?.step === 'loading') {
        change({ step: 'playing' });
    }
}

function fail(problem: string, inSettings = false): void {
    session.track?.stop();
    // The others would only fail too...
    waiting = [];
    change({ step: 'problem', problem, inSettings, speaker: undefined });
}

async function ask(
    method: 'get' | 'post' | 'delete',
    url: string,
    data?: Record<string, unknown>,
): Promise<string> {
    const answer = await http.getClient().request({
        method,
        url,
        data,
        headers: { Accept: 'application/json' },
    });

    return answer.data;
}

interface Refusal {
    message?: string;
    speaker?: VoiceModel;
    in_settings?: boolean;
}

function whyNot(error: unknown): Refusal {
    if (!(error instanceof HttpResponseError)) {
        return { message: UNREACHABLE };
    }

    const { status, data } = error.response;

    if (status === 401 || status === 419) {
        return { message: SIGNED_OUT };
    }

    // What anything else says isn't written for people...
    if (status !== 409 && status !== 502) {
        return {};
    }

    try {
        return JSON.parse(data) as Refusal;
    } catch {
        return {};
    }
}
