import type { Voice } from '@/lib/types';

/** The server has the same limit, in `listen.rs`. */
export const MAX_SECONDS = 600;

/** Quieter than this all the way through is a microphone that's off, or a room without anyone in it. */
const SILENCE = 0.006;
/** The shortest word takes longer than this, in seconds. */
const SHORTEST = 0.3;

/** What this browser can do. */
export interface Browser {
    /** Whether the page came over HTTPS or from this computer. Nowhere else has a microphone. */
    isSecure: boolean;
    records: boolean;
    /** Whether it turns speech into text itself. */
    recognises: boolean;
    /** Every browser on an iPhone or iPad is Safari inside, which often stops listening by itself. */
    isIPhone: boolean;
}

/** Who can listen here, or why nobody can. */
export type Way = 'model' | 'browser' | 'insecure' | 'gone' | 'keyboard' | 'off';

export function wayToListen({ listens, listener, gone }: Voice, browser: Browser): Way {
    if (listens === 'off') {
        return 'off';
    }

    if (!browser.isSecure) {
        return 'insecure';
    }

    if (gone) {
        return 'gone';
    }

    if (listener && browser.records) {
        return 'model';
    }

    return browser.recognises && !browser.isIPhone ? 'browser' : 'keyboard';
}

/** The first of these that a browser can record in. They're the ones every provider takes. */
export function recordingFormat(isSupported: (format: string) => boolean): string | undefined {
    return ['audio/webm;codecs=opus', 'audio/mp4', 'audio/ogg;codecs=opus', 'audio/webm'].find(
        isSupported,
    );
}

/** How loud a moment of sound is, from 0 to 1. */
export function loudness(samples: Float32Array): number {
    const power = samples.reduce((sum, sample) => sum + sample * sample, 0);

    return samples.length === 0 ? 0 : Math.sqrt(power / samples.length);
}

/** Models make something up when there's nothing to hear, or only the sound of a button. */
export function isSilence(loudest: number | undefined, seconds: number): boolean {
    return seconds < SHORTEST || (loudest !== undefined && loudest < SILENCE);
}

/** How high to draw a loudness, in percent. Speech is mostly between 0.01 and 0.3. */
export function barHeight(level: number): number {
    return Math.round(Math.min(1, Math.sqrt(level) * 1.8) * 88) + 12;
}

export function clock(seconds: number): string {
    return `${Math.floor(seconds / 60)}:${String(Math.floor(seconds % 60)).padStart(2, '0')}`;
}

/** Put what someone said in place of what's selected, with spaces where they belong. */
export function insertWords(
    text: string,
    words: string,
    start = text.length,
    end = start,
): { text: string; cursor: number } {
    const before = text.slice(0, start);
    const after = text.slice(end);
    const spoken = `${/[^\s([{“‘"'/]$/u.test(before) ? ' ' : ''}${words}`;
    const space = /^[^\s.,;:!?)\]}”’"']/u.test(after) ? ' ' : '';

    return { text: `${before}${spoken}${space}${after}`, cursor: start + spoken.length };
}
