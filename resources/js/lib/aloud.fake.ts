import type { Aloud, VoiceModel } from '@/lib/types';

/** Nothing that's connected can speak, so it's up to the device. */
export const ALOUD: Aloud = {
    speaks: 'model',
    speaker: null,
    gone: null,
    told: false,
    voice: null,
    usual_voice: null,
    device_voice: null,
};

export const SPEAKER: VoiceModel = {
    id: 'OpenRouter/google/gemini-3.8-flash-lite-tts',
    provider: 'open_router',
    label: 'OpenRouter',
    is_elsewhere: false,
    model: 'google/gemini-3.8-flash-lite-tts',
    name: 'Gemini 3.8 Flash Lite TTS',
    connection_id: 1,
    picked: false,
};
