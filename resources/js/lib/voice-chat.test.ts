import { http, HttpResponseError, router } from '@inertiajs/core';
import { afterEach, beforeEach, expect, spyOn, test } from 'bun:test';

import { currentReading, stopReading } from '@/lib/aloud';
import { ALOUD, SPEAKER, NO_LIVE } from '@/lib/aloud.fake';
import { forgetDrafts, readDraft } from '@/lib/drafts';
import { fakeMicrophone } from '@/lib/microphone.fake';
import type { FakeMicrophone } from '@/lib/microphone.fake';
import { element, fakePlayer } from '@/lib/player.fake';
import { forgetPlace, learnPlace } from '@/lib/transcribe';
import type { Voice } from '@/lib/types';
import {
    agreeToTalk,
    currentVoiceChat,
    endVoiceChat,
    interruptAnswer,
    muteVoiceChat,
    sayAnswers,
    startVoiceChat,
} from '@/lib/voice-chat';

const CHAT = '/nanos/1';
const LISTENER = { ...SPEAKER, id: 'listener', model: 'gpt-transcribe', name: 'GPT Transcribe' };
const VOICE: Voice = {
    listens: 'model',
    has_server: true,
    listener: LISTENER,
    gone: null,
    told: true,
    sends_at_once: false,
    aloud: { ...ALOUD, speaker: SPEAKER, told: true },
    live: NO_LIVE,
};
const CHROME = { isSecure: true, records: true, recognises: true, isIPhone: false };

const client = spyOn(http, 'getClient');
const reload = spyOn(router, 'reload');
const post = spyOn(router, 'post');

let browser: FakeMicrophone;
let player: ReturnType<typeof fakePlayer>;
let answers: Record<string, () => Promise<{ data: string }>>;
let asked: { url: string; data: unknown }[];
let sent: string[];
let failsWith: string | undefined;

beforeEach(() => {
    player = fakePlayer();
    browser = fakeMicrophone();
    // Each brings a window of its own...
    Object.assign(window, { speechSynthesis });
    browser.room.level = 0;
    asked = [];
    sent = [];
    failsWith = undefined;
    answers = {
        '/dictation': () => gives({ text: 'Hello there' }),
        '/nanos/1/readings': () => gives({ id: 'r', pieces: 1 }),
    };
    reload.mockImplementation(() => undefined);
    client.mockReturnValue({
        request: ({ url, data }: { url: string; data: unknown }) => {
            asked.push({ url, data });

            return answers[url]?.() ?? Promise.resolve({ data: '{}' });
        },
    } as unknown as ReturnType<typeof http.getClient>);
    post.mockImplementation((_url, data, options) => {
        sent.push((data as { message: string }).message);

        if (failsWith) {
            options?.onError?.({ message: failsWith });
        } else {
            options?.onSuccess?.({ component: 'Nanos/Show' } as never);
        }
    });
});

afterEach(() => {
    endVoiceChat();
    stopReading();
    forgetPlace();
    forgetDrafts();
    browser.remove();
    player.remove();
    client.mockReset();
    post.mockReset();
    reload.mockReset();
});

const gives = (answer: object) => Promise.resolve({ data: JSON.stringify(answer) });
const start = (voice = VOICE) =>
    startVoiceChat({ chat: CHAT, name: 'Pip', person: 1 }, voice, CHROME);
const look = () => Bun.sleep(120);

async function begin(voice = VOICE): Promise<void> {
    start(voice);
    await look();
}

/** Raise the voice for a second. */
async function speak(): Promise<void> {
    browser.room.level = 0.2;
    await look();
    browser.pass(1000);
    await look();
}

/** Say something and stop, long enough to be done. */
async function say(): Promise<void> {
    await speak();
    browser.room.level = 0;
    await look();
    browser.pass(1500);
    await look();
}

const problem = () => readDraft(CHAT).problem;

test('what they say is sent once they pause, and the answer is read', async () => {
    await begin();
    expect(currentVoiceChat()?.step).toBe('on');

    await say();
    expect(sent).toEqual(['Hello there']);
    expect(browser.isListening()).toBe(true);

    sayAnswers(CHAT, ['answer']);
    await look();
    expect(currentVoiceChat()?.isReading).toBe(true);
    expect(asked.at(-1)?.data).toMatchObject({ key: 'answer' });

    // It doesn't listen to itself...
    await say();
    expect(sent).toHaveLength(1);

    element.onended?.();
    await Bun.sleep(350);
    expect(currentVoiceChat()?.isReading).toBe(false);
    await look();
    await say();
    expect(sent).toHaveLength(2);
});

test('an answer waits until they are done speaking', async () => {
    await begin();
    await speak();
    expect(currentVoiceChat()?.isHeard).toBe(true);

    sayAnswers(CHAT, ['one', 'two']);
    await look();
    expect(currentReading()).toBeUndefined();

    browser.room.level = 0;
    await look();
    browser.pass(1500);
    await look();
    expect(currentReading()?.key).toBe('one');

    // Enough of that, and of what would come after it...
    interruptAnswer();
    await look();
    expect(currentReading()).toBeUndefined();
});

test('they first read where their voice and the answers go', async () => {
    start({ ...VOICE, aloud: { ...VOICE.aloud, told: false } });
    expect(currentVoiceChat()?.step).toBe('notice');
    expect(browser.isListening()).toBe(false);

    agreeToTalk();
    await look();
    sayAnswers(CHAT, ['answer']);
    await look();
    expect(asked.at(-1)?.data).toEqual({ key: 'answer', told: SPEAKER.id });
});

test('it hears nothing while it is muted', async () => {
    await begin();
    muteVoiceChat(true);
    await say();
    expect(sent).toEqual([]);

    muteVoiceChat(false);
    await look();
    await say();
    expect(sent).toHaveLength(1);
});

test('what was not sent is in the message box', async () => {
    failsWith = 'This nano is archived.';
    await begin();
    await say();

    expect(currentVoiceChat()).toBeUndefined();
    expect(browser.isListening()).toBe(false);
    expect(readDraft(CHAT)).toMatchObject({ text: 'Hello there', problem: failsWith });
});

test('words that come in after the end are theirs to send', async () => {
    const answer = Promise.withResolvers<{ data: string }>();
    answers['/dictation'] = () => answer.promise;
    await begin();
    await say();
    endVoiceChat();
    answer.resolve({ data: JSON.stringify({ text: 'One more thing' }) });
    await look();

    expect(sent).toEqual([]);
    expect(readDraft(CHAT).text).toBe('One more thing');
    expect(problem()).toContain('You ended the voice chat');
});

test('a language the server can’t write down doesn’t end the chat', async () => {
    answers['/dictation'] = () =>
        Promise.reject(
            new HttpResponseError('no', {
                status: 409,
                data: JSON.stringify({
                    message: 'That sounded like German.',
                    in_settings: true,
                    language: null,
                }),
                headers: {},
            }),
        );
    await begin();
    await say();

    // It may have heard wrong, or they say it again in another one...
    expect(currentVoiceChat()?.problem).toContain('German');
});

test('nobody else gets their voice without being asked', async () => {
    answers['/dictation'] = () =>
        Promise.reject(
            new HttpResponseError('no', {
                status: 409,
                data: JSON.stringify({ listener: LISTENER }),
                headers: {},
            }),
        );
    await begin();
    await say();

    expect(currentVoiceChat()).toBeUndefined();
    expect(problem()).toContain('goes somewhere else now');
});

test('one that was not understood does not end it', async () => {
    answers['/dictation'] = () => Promise.reject(new Error('offline'));
    await begin();
    await say();

    expect(currentVoiceChat()?.problem).toContain('Check your connection');
});

test('the browser can listen, and the device can read', async () => {
    const voice: Voice = { ...VOICE, listens: 'browser', listener: null, aloud: ALOUD };
    learnPlace(1, voice);
    answers['/nanos/1/readings'] = () => gives({ texts: ['Hi.'], voice: null });
    await begin(voice);
    browser.recognisers.at(-1)?.hear('What’s new?');
    await Bun.sleep(800);
    expect(sent).toEqual(['What’s new?']);

    sayAnswers(CHAT, ['answer']);
    await look();
    expect(player.spoken.map(({ text }) => text)).toEqual(['Hi.']);
});

test('without a microphone it says why', async () => {
    browser.microphone.answer = () => Promise.reject(new DOMException('no', 'NotAllowedError'));
    await begin();

    expect(currentVoiceChat()).toBeUndefined();
    expect(problem()).toContain('The microphone is blocked');

    startVoiceChat({ chat: CHAT, name: 'Pip', person: 1 }, VOICE, { ...CHROME, isSecure: false });
    expect(problem()).toContain('over HTTPS');
});
