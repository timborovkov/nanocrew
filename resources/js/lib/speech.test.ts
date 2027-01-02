import { describe, expect, test } from 'bun:test';

import { ALOUD, NO_LIVE } from '@/lib/aloud.fake';
import {
    barHeight,
    clock,
    insertWords,
    isSilence,
    loudness,
    recordingFormat,
    wayToListen,
} from '@/lib/speech';
import type { Voice } from '@/lib/types';

const voice: Voice = {
    listens: 'model',
    has_server: false,
    listener: {
        id: 'OpenRouter/openai/gpt-transcribe',
        provider: 'open_router',
        is_elsewhere: false,
        label: 'OpenRouter',
        model: 'openai/gpt-transcribe',
        name: 'OpenAI: GPT Transcribe',
        connection_id: 1,
        picked: false,
    },
    gone: null,
    told: false,
    sends_at_once: false,
    aloud: ALOUD,
    live: NO_LIVE,
};
const browser = { isSecure: true, records: true, recognises: true, isIPhone: false };

describe('wayToListen', () => {
    test('uses the model that can listen', () => {
        expect(wayToListen(voice, browser)).toBe('model');
        expect(wayToListen(voice, { ...browser, isIPhone: true })).toBe('model');
    });

    test('leaves it to the browser without a model', () => {
        const without = { ...voice, listener: null };

        expect(wayToListen(without, browser)).toBe('browser');
        expect(wayToListen({ ...without, listens: 'browser' }, browser)).toBe('browser');
    });

    test('points at the keyboard where the browser can’t be relied on', () => {
        const without = { ...voice, listener: null };

        expect(wayToListen(without, { ...browser, isIPhone: true })).toBe('keyboard');
        expect(wayToListen(without, { ...browser, recognises: false })).toBe('keyboard');
    });

    test('never swaps a picked model for something else', () => {
        const gone = { ...voice, listener: null, gone: 'openai/whisper-1' };

        expect(wayToListen(gone, browser)).toBe('gone');
    });

    test('can’t listen on plain http, whatever was chosen', () => {
        expect(wayToListen(voice, { ...browser, isSecure: false })).toBe('insecure');
    });

    test('stays away when it’s off', () => {
        const off: Voice = { ...voice, listens: 'off', listener: null };

        expect(wayToListen(off, { ...browser, isSecure: false })).toBe('off');
    });
});

test('records in what the browser and every provider know', () => {
    expect(recordingFormat(() => true)).toBe('audio/webm;codecs=opus');
    expect(recordingFormat((format) => format === 'audio/mp4')).toBe('audio/mp4');
    expect(recordingFormat(() => false)).toBeUndefined();
});

test('knows silence from speech', () => {
    expect(loudness(new Float32Array(8))).toBe(0);
    expect(loudness(new Float32Array())).toBe(0);
    expect(loudness(Float32Array.from([0.5, -0.5]))).toBeCloseTo(0.5);
    expect(isSilence(0.001, 2)).toBe(true);
    expect(isSilence(0.02, 2)).toBe(false);
    // Without a way to measure, the model gets to hear it...
    expect(isSilence(undefined, 2)).toBe(false);
    // Someone pressed it twice...
    expect(isSilence(0.2, 0.2)).toBe(true);
});

test('draws quiet and loud within the line', () => {
    expect(barHeight(0)).toBe(12);
    expect(barHeight(1)).toBe(100);
    expect(barHeight(0.02)).toBeGreaterThan(20);
});

test('shows the time', () => {
    expect([0, 9.9, 75, 600].map(clock)).toEqual(['0:00', '0:09', '1:15', '10:00']);
});

describe('insertWords', () => {
    test('puts them at the end', () => {
        expect(insertWords('', 'Buy milk.')).toEqual({ text: 'Buy milk.', cursor: 9 });
        expect(insertWords('Hi Pip,', 'buy milk.').text).toBe('Hi Pip, buy milk.');
        expect(insertWords('Hi Pip,\n', 'Buy milk.').text).toBe('Hi Pip,\nBuy milk.');
    });

    test('puts them at the cursor, with spaces around them', () => {
        expect(insertWords('Buy today', 'oat milk', 3)).toEqual({
            text: 'Buy oat milk today',
            cursor: 12,
        });
        expect(insertWords('Buy .', 'milk', 4).text).toBe('Buy milk.');
        expect(insertWords('Buy ()', 'oat', 5).text).toBe('Buy (oat)');
    });

    test('replaces what’s selected', () => {
        expect(insertWords('Buy tea today', 'milk', 4, 7).text).toBe('Buy milk today');
    });
});
