import type { Listener } from '@/lib/types';

/** What dictating costs, for the models whose maker charges by the minute. */
const COSTS: Record<string, string> = {
    'gpt-transcribe': 'about half a cent a minute',
    'openai/gpt-transcribe': 'about half a cent a minute',
    'gemini-transcribe-1': 'about a third of a cent a minute',
    'grok-voice-transcribe-2.0': 'about a sixth of a cent a minute',
};

/** Who gets the sound and what they do with it, in words for people who don't know the companies. */
export function whereSoundGoes(listener: Listener | null | undefined): string {
    if (!listener) {
        return 'Your browser turns your speech into text. For that it may send the sound to its maker, such as Google for Chrome. Nanocrew never gets the sound.';
    }

    const { provider, label, name, model, connection_id, is_elsewhere } = listener;
    const cost = is_elsewhere ? undefined : COSTS[model];
    const account = connection_id === null ? 'the server’s key' : 'your account';
    const price = cost && ` It costs ${cost} on ${account}.`;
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
