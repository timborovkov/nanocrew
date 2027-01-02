import type { LiveModel, VoiceModel } from '@/lib/types';

/** What dictating costs, for the models whose maker charges by the minute. */
const COSTS: Record<string, string> = {
    'gpt-transcribe': 'about half a cent a minute',
    'openai/gpt-transcribe': 'about half a cent a minute',
    'gemini-transcribe-1': 'about a third of a cent a minute',
    'grok-voice-transcribe-2.0': 'about a sixth of a cent a minute',
};

/** What reading aloud costs. The price of the first one is what its maker asks from January 2027. */
const SPEAKING_COSTS: Record<string, string> = {
    'google/gemini-3.8-flash-lite-tts': 'about two cents a minute',
    'x-ai/grok-voice-tts-1.0': 'about one and a half cents a minute',
    'gemini-3.8-flash-lite-tts': 'about two cents a minute',
    'grok-voice-tts-1.0': 'about one and a half cents a minute',
};

/** Who gets the sound and what they do with it, in words for people who don't know the companies. */
export function whereSoundGoes(listener: VoiceModel | null | undefined): string {
    if (!listener) {
        return 'Your browser turns your speech into text. For that it may send the sound to its maker, such as Google for Chrome. Nanocrew never gets the sound.';
    }

    if (!listener.provider) {
        return 'Nanocrew writes it down itself, on this server. The sound goes to nobody else and isn’t kept, and it’s free. A model you connect gets more words right.';
    }

    const { provider, label, name, model, connection_id, is_elsewhere } = listener;
    const cost = is_elsewhere ? undefined : COSTS[model];
    const price = cost && ` It costs ${cost} on ${account(connection_id)}.`;
    const kept = ' Nanocrew doesn’t keep it.';

    if (is_elsewhere) {
        return `The sound goes to ${name} on ${label}.${kept}`;
    }

    switch (provider) {
        case 'open_router':
            return `The sound goes to OpenRouter, which passes it on to a company that runs ${name}. Only ones that don’t train on it are asked.${kept}${price ?? ' OpenRouter lists what it costs.'}`;
        case 'gemini':
            return `The sound goes to Google (${name}). On Google’s free plan, Google may use it to improve its products.${kept}${price ?? ''}`;
        default:
            return `The sound goes to ${label} (${name}).${kept}${price ?? ''}`;
    }
}

/** Who gets the sound of a live talk, and what else, like `whereSoundGoes`. */
export function whereTalkGoes({ label, name }: LiveModel): string {
    return `The sound of both of you goes to ${label}, which passes it on to a company that runs ${name}. It also gets what the nano’s job is, the last messages of the chat, and what comes of your requests. What they may do with it is up to their terms. Nanocrew doesn’t keep the sound. You pay by the minute or by how much is said, on your account. ${label} lists what it costs.`;
}

/** Who gets the text of an answer to read it aloud, like `whereSoundGoes`. */
export function whereTextGoes(speaker: VoiceModel): string {
    const { provider, label, name, model, connection_id, is_elsewhere } = speaker;
    const cost = is_elsewhere ? undefined : SPEAKING_COSTS[model];
    const price = cost && ` It costs ${cost} on ${account(connection_id)}.`;

    if (is_elsewhere) {
        return `The text goes to ${name} on ${label}.`;
    }

    switch (provider) {
        case 'open_router':
            return `The text goes to OpenRouter, which passes it on to a company that runs ${name}. Only ones that don’t train on it are asked.${price ?? ' OpenRouter lists what it costs.'}`;
        case 'gemini':
            return `The text goes to Google (${name}). On Google’s free plan, Google may use it to improve its products.${price ?? ''}`;
        default:
            return `The text goes to ${label} (${name}).${price ?? ''}`;
    }
}

function account(connectionId: number | null): string {
    return connectionId === null ? 'the server’s key' : 'your account';
}

/** Some models name their voices like files. */
export function voiceName(voice: string): string {
    return /^[a-z]+$/.test(voice) ? voice.charAt(0).toUpperCase() + voice.slice(1) : voice;
}

/** The voices of a model, once the server has said which it has. */
export interface KnownVoices {
    model: string | undefined;
    voices: string[] | undefined;
}

/**
 * The voices to choose from now. Every save answers with the page's props, and optional ones like
 * the voices aren't in there, so a model keeps the ones it had.
 */
export function keepVoices(
    known: KnownVoices,
    model: string | undefined,
    sent: string[] | undefined,
): KnownVoices {
    return { model, voices: sent ?? (known.model === model ? known.voices : undefined) };
}
