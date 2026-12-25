import { http, HttpResponseError, router } from '@inertiajs/core';
import { afterAll, afterEach, beforeEach, expect, spyOn, test } from 'bun:test';

import {
    agreeToRead,
    currentReading,
    keepQuiet,
    pauseReading,
    readAloud,
    readByItself,
    readOnDevice,
    resumeReading,
    stopReading,
    stopReadingIn,
} from '@/lib/aloud';
import { ALOUD, SPEAKER } from '@/lib/aloud.fake';
import { chooseVoice } from '@/lib/player';
import { deviceVoice, element, fakePlayer } from '@/lib/player.fake';
import type { Aloud } from '@/lib/types';

const TOLD: Aloud = { ...ALOUD, speaker: SPEAKER, told: true };
const FIRST = { place: '/nanos/1', key: '1-0' };
const SECOND = { place: '/nanos/1', key: '2-0' };
const THIRD = { place: '/nanos/1', key: '3-0' };

interface Sent {
    method: string;
    url: string;
    data?: Record<string, unknown>;
}

const client = spyOn(http, 'getClient');
const reload = spyOn(router, 'reload');
const patch = spyOn(router, 'patch');

let player: ReturnType<typeof fakePlayer>;
let sent: Sent[];
/** What the server says next, by method. */
let answers: { post: () => string; get: () => string };

beforeEach(() => {
    player = fakePlayer();
    sent = [];
    answers = { post: () => JSON.stringify({ id: 'abc', pieces: 2 }), get: () => '' };
    element.refusal = undefined;
    reload.mockReset();
    reload.mockImplementation(() => undefined);
    patch.mockReset();
    client.mockReturnValue({
        request: (request: Sent) => {
            sent.push(request);

            return new Promise((resolve) => {
                const { method } = request;
                resolve({ data: method === 'delete' ? '' : answers[method as 'post' | 'get']() });
            });
        },
    } as unknown as ReturnType<typeof http.getClient>);
});

afterEach(() => {
    stopReading();
    keepQuiet(false);
    player.remove();
    client.mockReset();
});

afterAll(() => {
    [client, reload, patch].forEach((spy) => spy.mockRestore());
});

const settle = () => Bun.sleep(1);
const step = () => currentReading()?.step;
const asked = (method: string) => sent.filter((request) => request.method === method);

function refusal(status: number, body: object | string) {
    return () => {
        const data = typeof body === 'string' ? body : JSON.stringify(body);

        throw new HttpResponseError('refused', { status, data, headers: {} });
    };
}

test('one piece plays after the other', async () => {
    readAloud(FIRST, TOLD);
    expect(step()).toBe('loading');
    await settle();

    expect(asked('post')).toMatchObject([{ url: '/nanos/1/readings', data: { key: '1-0' } }]);
    expect(element.src).toBe('/readings/abc/0');
    expect(step()).toBe('playing');

    element.onended?.();
    await settle();
    expect(element.src).toBe('/readings/abc/1');

    element.onended?.();
    await settle();
    expect(currentReading()).toBeUndefined();
    expect(asked('delete').map(({ url }) => url)).toEqual(['/readings/abc']);
});

test('nothing is sent before they know who gets the text', async () => {
    readAloud(FIRST, { ...TOLD, told: false });
    await settle();
    expect(step()).toBe('notice');
    expect(sent).toEqual([]);

    agreeToRead();
    await settle();
    expect(asked('post')[0]?.data).toEqual({ key: '1-0', told: SPEAKER.id });
    expect(reload).toHaveBeenCalledWith({ only: ['voice'] });
    expect(step()).toBe('playing');
});

test('they are asked again once it is someone else', async () => {
    const speaker = { ...SPEAKER, id: 'another' };
    answers.post = refusal(409, { message: 'Moved.', speaker });
    readAloud(FIRST, TOLD);
    await settle();

    expect(currentReading()).toMatchObject({ step: 'notice', isMoved: true, speaker });
    expect(reload).toHaveBeenCalled();
});

test('their device can read it instead', async () => {
    readAloud(FIRST, { ...TOLD, told: false });
    readOnDevice();
    await settle();
    expect(sent).toEqual([]);

    const [url, data, options] = patch.mock.calls[0] ?? [];
    expect([url, data]).toEqual(['/settings/voice', { speaks: 'device' }]);
    answers.post = () => JSON.stringify({ texts: ['One.', 'Two.'], voice: null });
    options?.onSuccess?.({} as never);
    options?.onFinish?.({} as never);
    await settle();

    expect(player.spoken.map(({ text }) => text)).toEqual(['One.']);
    player.spoken[0]?.onend?.();
    await settle();
    expect(player.spoken.map(({ text }) => text)).toEqual(['One.', 'Two.']);
});

test('it can pause, go on and stop', async () => {
    readAloud(FIRST, TOLD);
    await settle();
    pauseReading();
    expect([step(), element.isPaused]).toEqual(['paused', true]);
    resumeReading();
    await settle();
    expect([step(), element.isPaused]).toEqual(['playing', false]);
    stopReading();
    expect([currentReading(), element.isPaused, element.src]).toEqual([undefined, true, '']);
});

test('a device reads a piece again after a pause', async () => {
    answers.post = () => JSON.stringify({ texts: ['One.', 'Two.'], voice: null });
    readAloud(FIRST, ALOUD);
    await settle();
    pauseReading();
    expect(step()).toBe('paused');
    resumeReading();
    await settle();

    expect(step()).toBe('playing');
    expect(player.spoken.map(({ text }) => text)).toEqual(['One.', 'One.']);
});

test('only one thing is read at a time', async () => {
    readAloud(FIRST, TOLD);
    await settle();
    readAloud(SECOND, TOLD);
    await settle();
    expect(currentReading()?.key).toBe('2-0');

    // What comes in by itself interrupts nobody...
    readByItself(FIRST);
    expect(currentReading()?.key).toBe('2-0');
});

/** Hear the rest of what's read now. */
async function hearOut() {
    await settle();
    element.onended?.();
    await settle();
    element.onended?.();
    await settle();
}

test('new answers are read one after the other', async () => {
    [FIRST, SECOND, THIRD].forEach(readByItself);

    for (const { key } of [FIRST, SECOND, THIRD]) {
        expect(currentReading()?.key).toBe(key);
        // oxlint-disable-next-line no-await-in-loop
        await hearOut();
    }

    expect(currentReading()).toBeUndefined();
});

test('nothing follows once they stop it, leave or it fails', async () => {
    const endings = [
        stopReading,
        () => stopReadingIn('/nanos/1'),
        () => {
            answers.get = refusal(502, { message: 'Out of credit.' });
            element.onerror?.();
        },
    ];

    for (const end of endings) {
        readByItself(FIRST);
        readByItself(SECOND);
        // oxlint-disable-next-line no-await-in-loop
        await settle();
        end();
        // oxlint-disable-next-line no-await-in-loop
        await settle();
        readByItself(THIRD);
        expect(currentReading()?.key).toBe('3-0');
        // oxlint-disable-next-line no-await-in-loop
        await hearOut();
        expect(currentReading()).toBeUndefined();
    }
});

test('nothing is read while the microphone listens', async () => {
    readByItself(FIRST);
    readByItself(SECOND);
    await settle();
    keepQuiet(true);
    expect([currentReading(), element.src]).toEqual([undefined, '']);

    readAloud(FIRST, TOLD);
    readByItself(THIRD);
    await settle();
    expect(currentReading()).toBeUndefined();

    // What came in meanwhile is read then, and what was there before is not...
    keepQuiet(false);
    expect(currentReading()?.key).toBe('3-0');
    await hearOut();
    expect(currentReading()).toBeUndefined();
});

test('what waits is forgotten when they leave its chat', () => {
    keepQuiet(true);
    readByItself(FIRST);
    stopReadingIn('/nanos/1');
    keepQuiet(false);
    expect(currentReading()).toBeUndefined();
});

test('what is stopped before it began is not played', async () => {
    readAloud(FIRST, TOLD);
    stopReading();
    await settle();

    expect(element.src).toBe('');
    expect(asked('delete').map(({ url }) => url)).toEqual(['/readings/abc']);
});

test('it stops when they leave its chat', async () => {
    readAloud(FIRST, TOLD);
    await settle();
    stopReadingIn('/nanos/2');
    expect(step()).toBe('playing');
    stopReadingIn('/nanos/1');
    expect(currentReading()).toBeUndefined();
});

test('nothing pops up for what is read by itself', async () => {
    answers.post = refusal(409, { message: 'Moved.', speaker: SPEAKER });
    readByItself(FIRST);
    await settle();
    expect(currentReading()?.problem).toContain('Press play');

    // A phone may want a tap first...
    answers.post = () => JSON.stringify({ id: 'abc', pieces: 2 });
    element.refusal = 'NotAllowedError';
    readByItself(SECOND);
    await settle();
    expect(currentReading()).toMatchObject({ key: '2-0', step: 'problem' });
    expect(currentReading()?.problem).toContain('tap');
});

test('a sound that fails says why', async () => {
    readAloud(FIRST, TOLD);
    await settle();
    answers.get = refusal(502, { message: 'OpenRouter is out of credit.', in_settings: true });
    element.onerror?.();
    await settle();

    expect(currentReading()).toMatchObject({
        step: 'problem',
        problem: 'OpenRouter is out of credit.',
        inSettings: true,
    });
});

test('what a broken server says is not shown', async () => {
    for (const [status, body] of [
        [500, 'panicked at src/main.rs'],
        [409, '<html>'],
    ] as const) {
        answers.post = refusal(status, body);
        readAloud(FIRST, TOLD);
        // oxlint-disable-next-line no-await-in-loop
        await settle();
        expect(currentReading()?.problem).toBe('Reading it aloud didn’t work. Try again.');
    }
});

test('a sample of a voice says itself who gets the text', async () => {
    const sample = { place: 'samples', key: 'Puck', sample: { voice: 'Puck', onDevice: false } };
    readAloud(sample, { ...TOLD, told: false });
    await settle();

    expect(asked('post')).toMatchObject([
        { url: '/settings/voice/sample', data: { voice: 'Puck', told: SPEAKER.id } },
    ]);

    readAloud({ ...sample, sample: { voice: 'Anna', onDevice: true } }, TOLD);
    await settle();
    expect(asked('post')).toHaveLength(1);
    expect(player.spoken).toHaveLength(1);
});

test('a device picks a voice for their language', () => {
    const voices = [
        deviceVoice('Thomas', 'fr-FR', { default: true }),
        deviceVoice('Samantha', 'en_US'),
        deviceVoice('Daniel', 'en-GB'),
    ];

    expect(chooseVoice(voices, 'Samantha', 'en-GB')?.name).toBe('Samantha');
    expect(chooseVoice(voices, 'Gone', 'en-GB')?.name).toBe('Daniel');
    expect(chooseVoice(voices, null, 'en-AU')?.name).toBe('Samantha');
    expect(chooseVoice(voices, null, 'nl')?.name).toBe('Thomas');
    expect(chooseVoice([], null, 'nl')).toBeUndefined();
});
