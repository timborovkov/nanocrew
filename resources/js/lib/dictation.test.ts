import { http, HttpResponseError, router } from '@inertiajs/core';
import { afterEach, beforeEach, expect, spyOn, test } from 'bun:test';

import { currentReading, readByItself, stopReading } from '@/lib/aloud';
import { ALOUD, NO_LIVE } from '@/lib/aloud.fake';
import {
    addLanguage,
    agreeToListen,
    cancelDictation,
    currentDictation,
    decline,
    finishDictation,
    forgetDictation,
    isDictating,
    retryDictation,
    startDictation,
    takeWords,
} from '@/lib/dictation';
import { currentWork, mayLeave, mayReload } from '@/lib/busy';
import { changeDraft, forgetDrafts, readDraft } from '@/lib/drafts';
import { fill } from '@/lib/message';
import { chooseChat, drop, isSharing, receive } from '@/lib/share';
import { learnPlace } from '@/lib/transcribe';
import type { VoiceModel, Voice } from '@/lib/types';
import { fakeMicrophone, refuseToRecognise } from '@/lib/microphone.fake';
import type { FakeMicrophone } from '@/lib/microphone.fake';

const OPENAI: VoiceModel = {
    id: 'openai',
    provider: 'open_ai',
    label: 'OpenAI',
    is_elsewhere: false,
    model: 'gpt-transcribe',
    name: 'GPT Transcribe',
    connection_id: 1,
    picked: false,
};
const OPENROUTER: VoiceModel = { ...OPENAI, id: 'openrouter', provider: 'open_router' };
const HERE: VoiceModel = {
    ...OPENAI,
    id: 'here/tinyasr',
    provider: null,
    label: 'This server',
    connection_id: null,
};
const CHROME = { isSecure: true, records: true, recognises: true, isIPhone: false };

const client = spyOn(http, 'getClient');
const reload = spyOn(router, 'reload');
const post = spyOn(router, 'post');

let browser: FakeMicrophone;
let sent: { form: FormData; answer: PromiseWithResolvers<{ data: string }> }[];
let leave: (() => void)[];

beforeEach(() => {
    browser = fakeMicrophone();
    sent = [];
    leave = [];
    reload.mockReset();
    reload.mockImplementation(() => undefined);
    client.mockReturnValue({
        request: ({ data }: { data: FormData }) => {
            const answer = Promise.withResolvers<{ data: string }>();
            sent.push({ form: data, answer });

            return answer.promise;
        },
    } as unknown as ReturnType<typeof http.getClient>);
});

afterEach(() => {
    forgetDictation();
    forgetDrafts();
    leave.forEach((left) => left());
    browser.remove();
    client.mockReset();
    post.mockReset();
});

function voice(listener: VoiceModel | null, changes: Partial<Voice> = {}): Voice {
    return {
        listens: 'model',
        has_server: false,
        listener,
        gone: null,
        told: false,
        sends_at_once: false,
        aloud: ALOUD,
        live: NO_LIVE,
        ...changes,
    };
}

function press(chat: string, choice: Voice, person = 1): void {
    startDictation({ chat, name: `Nano ${chat.at(-1)}`, person }, choice, CHROME);
}

/** Nothing in the fake browser takes any time, so by then it has all happened. */
const settle = () => Bun.sleep(1);

const step = () => currentDictation()?.step;

/** Say something in a chat, and leave it at the provider. */
async function say(chat: string, choice = voice(OPENAI, { told: true })): Promise<void> {
    press(chat, choice);
    await settle();
    expect(step()).toBe('recording');
    finishDictation();
    await settle();
    expect(step()).toBe('writing');
}

async function answer(text: string): Promise<void> {
    sent.at(-1)?.answer.resolve({ data: JSON.stringify({ text }) });
    await settle();
}

async function refuse(status: number, body: object = { message: 'Why not.' }): Promise<void> {
    const response = { status, data: JSON.stringify(body), headers: {} };
    sent.at(-1)?.answer.reject(new HttpResponseError('refused', response));
    await settle();
}

/** Open a chat, and get what's put in its message box. */
function open(chat: string): string[] {
    const words: string[] = [];
    leave.push(takeWords(chat, (said) => words.push(said)));

    return words;
}

test('the words go to the chat they were said in', async () => {
    const words = open('/nanos/1');
    await say('/nanos/1');
    expect(browser.holdsTab()).toBe(true);
    await answer('hello');

    expect(words).toEqual(['hello']);
    expect(currentDictation()).toBeUndefined();
    expect(browser.holdsTab()).toBe(false);
    expect(browser.isListening()).toBe(false);
});

test('nobody loses what they said by speaking somewhere else', async () => {
    open('/nanos/1');
    await say('/nanos/1');
    leave[0]?.();
    open('/nanos/2');
    press('/nanos/2', voice(OPENAI, { told: true }));

    expect(currentDictation()).toMatchObject({ chat: '/nanos/1', name: 'Nano 1', isOpen: false });

    await answer('hello');
    expect(readDraft('/nanos/1').text).toBe('hello');
    expect(browser.recorders).toHaveLength(1);

    // Now there's nothing to lose.
    press('/nanos/2', voice(OPENAI, { told: true }));
    expect(currentDictation()?.chat).toBe('/nanos/2');
});

test('a recording waits until it is sent or dismissed', async () => {
    open('/nanos/3');
    await say('/nanos/3');
    leave[0]?.();
    await refuse(502);

    expect(currentDictation()).toMatchObject({ step: 'problem', canRetry: true, isOpen: false });

    for (const chat of ['/nanos/3', '/nanos/4']) {
        press(chat, voice(OPENAI, { told: true }));
        expect(step()).toBe('problem');
    }

    const words = open('/nanos/3');
    expect(currentDictation()?.isOpen).toBe(true);
    retryDictation();
    await answer('hello again');
    expect(words).toEqual(['hello again']);

    await say('/nanos/3');
    await refuse(502);
    cancelDictation();
    expect(isDictating()).toBe(false);
});

test('only the last place they agreed to counts', async () => {
    const speakThrough = async (listener: VoiceModel | null) => {
        press('/nanos/1', voice(listener));
        const asked = step() === 'notice';
        agreeToListen();
        await settle();
        cancelDictation();

        return asked;
    };

    expect(await speakThrough(null)).toBe(true);
    expect(await speakThrough(null)).toBe(false);
    expect(await speakThrough(OPENAI)).toBe(true);
    expect(await speakThrough(OPENAI)).toBe(false);
    // Their key is gone, so it's up to the browser again...
    expect(await speakThrough(null)).toBe(true);

    // The server knows about OpenAI from another day...
    press('/nanos/1', voice(OPENAI, { told: true }));
    expect(step()).toBe('notice');
});

test('settings say where it goes too', () => {
    learnPlace(1, voice(null, { listens: 'browser' }));
    press('/nanos/1', voice(null));
    expect(step()).toBe('asking');
    cancelDictation();

    learnPlace(1, voice(OPENAI, { told: true }));
    press('/nanos/1', voice(null));
    expect(step()).toBe('notice');
});

test('what one person agreed to is not for the next', async () => {
    press('/nanos/1', voice(null));
    agreeToListen();
    await settle();
    cancelDictation();

    press('/nanos/1', voice(null), 2);
    expect(step()).toBe('notice');
});

test('a recording waits for a yes when it would go somewhere else', async () => {
    const words = open('/nanos/1');
    await say('/nanos/1');
    await refuse(409, { message: 'Somewhere else.', listener: OPENROUTER });

    expect(currentDictation()).toMatchObject({ step: 'notice', listener: OPENROUTER });
    expect(isDictating()).toBe(true);
    expect(reload).toHaveBeenCalledTimes(1);

    decline();
    expect(currentDictation()).toMatchObject({ step: 'problem', canRetry: true });
    expect(sent).toHaveLength(1);

    // Trying again asks again, since the server still says no...
    retryDictation();
    await refuse(409, { message: 'Somewhere else.', listener: OPENROUTER });
    agreeToListen();
    await settle();
    expect(sent).toHaveLength(3);
    expect(sent[2]?.form.get('told')).toBe('openrouter');
    expect(browser.recorders).toHaveLength(1);

    await answer('hello');
    expect(words).toEqual(['hello']);
});

test('a recording stays while nothing can listen', async () => {
    open('/nanos/1');
    await say('/nanos/1');
    await refuse(409, { message: 'The model you picked is gone.', in_settings: true });

    expect(currentDictation()).toMatchObject({
        problem: 'The model you picked is gone.',
        canRetry: true,
        inSettings: true,
    });
});

test('nobody is asked when the server itself listens', () => {
    press('/nanos/1', voice(HERE, { listens: 'server', has_server: true }));
    expect(step()).not.toBe('notice');
});

test('what someone said waits while its language is added', async () => {
    const words = open('/nanos/1');
    const language = { pack: 'fr-de', name: 'German', megabytes: 33 };
    post.mockImplementation(() => undefined);
    await say('/nanos/1', voice(HERE, { has_server: true }));
    await refuse(409, { message: 'German isn’t added.', in_settings: true, language });
    expect(currentDictation()).toMatchObject({ language, canRetry: true });

    addLanguage();
    expect(post.mock.calls[0]?.slice(0, 2)).toEqual([
        '/settings/voice/languages',
        { pack: 'fr-de' },
    ]);
    expect(currentDictation()).toMatchObject({ canRetry: true, language: undefined });
    expect(currentDictation()?.problem).toContain('Adding German');

    retryDictation();
    await answer('Guten Tag');
    expect(words).toEqual(['Guten Tag']);
});

test('trying again is only for what may work then', async () => {
    for (const [status, canRetry] of [
        [413, false],
        [422, false],
        [419, true],
        [429, true],
        [500, true],
    ] as const) {
        await say('/nanos/1');
        await refuse(status);
        expect(currentDictation()).toMatchObject({ step: 'problem', canRetry });
        cancelDictation();
    }

    await say('/nanos/1');
    sent.at(-1)?.answer.reject(new TypeError('Failed to fetch'));
    await settle();
    expect(currentDictation()?.problem).toContain('Check your connection');
    expect(isDictating()).toBe(true);
});

test('the microphone is let go of however it ends', async () => {
    press('/nanos/1', voice(OPENAI, { told: true }));
    await settle();
    expect(browser.isListening()).toBe(true);
    cancelDictation();
    await settle();
    expect(browser.isListening()).toBe(false);
    expect(sent).toHaveLength(0);

    // They gave up while the browser was still asking...
    const allowed = Promise.withResolvers<void>();
    browser.microphone.answer = () => allowed.promise;
    press('/nanos/1', voice(OPENAI, { told: true }));
    cancelDictation();
    allowed.resolve();
    await settle();
    expect(browser.isListening()).toBe(false);

    browser.microphone.answer = () => Promise.reject(new DOMException('no', 'NotAllowedError'));
    press('/nanos/1', voice(OPENAI, { told: true }));
    await settle();
    expect(currentDictation()?.problem).toContain('blocked');
    expect(isDictating()).toBe(false);
});

test('leaving a chat writes down what was said so far', async () => {
    open('/nanos/5');
    press('/nanos/5', voice(OPENAI, { told: true, sends_at_once: true }));
    await settle();
    leave[0]?.();
    await settle();
    await answer('on my way');

    expect(readDraft('/nanos/5')).toMatchObject({
        text: 'on my way',
        problem: 'You left before this was sent. Read it and send it.',
    });
});

test('the browser listens on through pauses, and says when it can not', async () => {
    learnPlace(1, voice(null, { listens: 'browser' }));
    const words = open('/nanos/1');

    press('/nanos/1', voice(null));
    await settle();
    const [listening] = browser.recognisers;
    listening?.hear('buy');
    listening?.stop();
    await settle();
    expect(listening?.runs).toBe(2);
    listening?.hear('milk');
    finishDictation();
    await settle();
    expect(words).toEqual(['buy milk']);

    press('/nanos/1', voice(null));
    await settle();
    browser.recognisers[1]?.fail('aborted');
    expect(currentDictation()?.problem).toContain('stopped listening');
    expect(browser.recognisers[1]?.runs).toBe(1);

    // What was said before it stopped still counts...
    press('/nanos/1', voice(null));
    await settle();
    browser.recognisers[2]?.hear('and basil');
    browser.recognisers[2]?.fail('aborted');
    expect(words).toEqual(['buy milk', 'and basil']);

    refuseToRecognise(true);
    press('/nanos/1', voice(null));
    await settle();
    expect(currentDictation()?.problem).toContain('didn’t start');
});

test('a share that comes while someone speaks loses neither', async () => {
    Object.assign(window, { location: { pathname: '/nanos/1' } });
    Object.defineProperty(globalThis, 'document', {
        configurable: true,
        value: { querySelector: () => null },
    });

    try {
        const close = takeWords('/nanos/1', () => undefined);
        expect(mayLeave(currentWork())).toBe(true);

        learnPlace(1, voice(OPENAI, { told: true }));
        press('/nanos/1', voice(OPENAI));
        await settle();
        expect(step()).toBe('recording');
        // Neither a share nor a notification or an update takes them away...
        expect(mayLeave(currentWork())).toBe(false);
        expect(mayReload(currentWork())).toBe(false);

        receive([{ id: 'one', text: 'A recipe', files: [] }]);
        expect(step()).toBe('recording');

        // They go and choose the same chat for it, which writes down what they said.
        close();
        await settle();
        expect(step()).toBe('writing');
        chooseChat('/nanos/1', ['one']);
        fill('/nanos/1', () => true);
        sent[0]?.answer.resolve({ data: JSON.stringify({ text: 'Cook this' }) });
        await settle();

        expect(isSharing()).toBe(false);
        expect(readDraft('/nanos/1').text).toBe('A recipe Cook this');
        expect(mayLeave(currentWork())).toBe(true);
    } finally {
        drop();
        Reflect.deleteProperty(globalThis, 'document');
    }
});

test('nothing goes anywhere when the button was only pressed twice', async () => {
    browser.speech.seconds = 0.2;
    learnPlace(1, voice(OPENAI, { told: true }));
    press('/nanos/1', voice(OPENAI));
    await settle();
    finishDictation();
    await settle();

    expect(sent).toEqual([]);
    expect(currentDictation()?.problem).toContain('Nothing was heard');
});

test('a message box knows whether they went on typing', async () => {
    const heard: boolean[] = [];
    leave.push(takeWords('/nanos/1', (_, isTyping) => heard.push(isTyping)));

    // What they type while they speak belongs to it...
    learnPlace(1, voice(OPENAI, { told: true }));
    press('/nanos/1', voice(OPENAI));
    await settle();
    changeDraft('/nanos/1', () => ({ text: 'Dear' }));
    finishDictation();
    await settle();
    await answer('hello');
    expect(heard).toEqual([false]);

    await say('/nanos/1');
    changeDraft('/nanos/1', () => ({ text: 'Dear Tess, I wa' }));
    await answer('hello');
    expect(heard).toEqual([false, true]);
});

test('a recording waits for whoever was signed out', async () => {
    await say('/nanos/1');
    await refuse(401);

    expect(currentDictation()).toMatchObject({ canRetry: true, inSettings: false });
    expect(currentDictation()?.problem).toContain('your recording waits here');
});

test('nothing is read aloud while the microphone listens', async () => {
    const answer = { place: '/nanos/1', key: '1-0' };
    press('/nanos/1', voice(OPENAI));
    expect(step()).toBe('notice');
    readByItself(answer);
    expect(currentReading()).toBeDefined();

    agreeToListen();
    expect(step()).toBe('asking');
    expect(currentReading()).toBeUndefined();

    await settle();
    expect(step()).toBe('recording');
    readByItself(answer);
    expect(currentReading()).toBeUndefined();

    finishDictation();
    expect(currentReading()).toMatchObject(answer);
    stopReading();
});
