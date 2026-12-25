import { expect, test } from 'bun:test';

import { howMuchWasHeard, readSound } from '@/lib/live-sound';

const bytes = (...samples: number[]) => Int16Array.from(samples).buffer;

test('the sound becomes what a browser plays', () => {
    expect([...readSound(bytes(0, 16_384, -32_768))]).toEqual([0, 0.5, -1]);
    expect(readSound(new ArrayBuffer(3))).toHaveLength(1);
});

test('what was heard is counted until it was cut off', () => {
    const pieces = [
        { item: 'a', startsAt: 1, seconds: 0.5 },
        { item: 'a', startsAt: 1.5, seconds: 0.5 },
        { item: 'b', startsAt: 2, seconds: 1 },
    ];

    expect(howMuchWasHeard(pieces, { a: 2 }, 1.75)).toEqual([
        { item: 'a', ms: 2750 },
        { item: 'b', ms: 0 },
    ]);
    expect(howMuchWasHeard([], {}, 5)).toEqual([]);
});

interface Processor {
    port: { postMessage: (sound: ArrayBuffer) => void };
    process: (inputs: Float32Array[][]) => boolean;
}

/** What comes out of the microphone's own thread, for a second of a steady sound. */
async function captured(rate: number): Promise<number[]> {
    const sound: number[] = [];
    let made: (new () => Processor) | undefined;

    Object.assign(globalThis, {
        sampleRate: rate,
        AudioWorkletProcessor: class {
            port = { postMessage: (part: ArrayBuffer) => sound.push(...new Int16Array(part)) };
        },
        registerProcessor: (_name: string, processor: new () => Processor) => {
            made = processor;
        },
    });
    await import(`./microphone.worklet.js?${rate}`);

    const processor = new made!();

    for (let sent = 0; sent < rate; sent += 128) {
        processor.process([[new Float32Array(128).fill(0.5)]]);
    }

    processor.process([[]]);

    return sound;
}

test.each([16_000, 24_000, 44_100, 48_000])(
    'a microphone at %i samples a second is brought to ours',
    async (rate) => {
        const sound = await captured(rate);

        expect(sound.length).toBeGreaterThanOrEqual(23_040);
        expect(sound.length).toBeLessThanOrEqual(24_960);
        expect(new Set(sound)).toEqual(new Set([16_384]));
    },
);
