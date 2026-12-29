import { canMakePictures, planNeeds, wherePicturesGo } from '@/lib/picture-models';
import type { Connection, MainModel, PictureModel, Voice } from '@/lib/types';
import { whereSoundGoes, whereTalkGoes, whereTextGoes } from '@/lib/voices';

/** What a model can do for someone's nanos. */
export type JobKey = 'thinking' | 'pictures' | 'dictation' | 'aloud' | 'talking';

/** Who does one of them now. */
export interface Job {
    key: JobKey;
    label: string;
    /** The model's name, or what's there without one. */
    by: string;
    /** What that means, in a sentence or two. */
    about: string;
    /** Whether it doesn't work and should. */
    is_broken?: boolean;
    /** Whether they chose that no model does it, so there's none to pick until they change that. */
    has_no_model?: boolean;
    /** Who gets what, and what it costs. */
    terms?: string;
}

interface Models {
    connections: Connection[];
    mainModel: MainModel | null;
    pictureModel: PictureModel | null;
    voice: Voice | null;
}

/** Every job, with who does it now, so nobody has to pick a model to find out what they have. */
export function modelJobs({ connections, mainModel, pictureModel, voice }: Models): Job[] {
    return [
        thinking(mainModel),
        pictures(pictureModel, connections),
        ...(voice ? [dictation(voice, connections), aloud(voice), talking(voice)] : []),
    ];
}

function thinking(mainModel: MainModel | null): Job {
    const name = mainModel?.connection_id ? mainModel.name : mainModel?.server;

    return {
        key: 'thinking',
        label: 'Thinking',
        by: name ?? 'None',
        about: name
            ? 'Everything your nanos do, unless you give one its own model.'
            : 'Your nanos can’t work until you pick one.',
        is_broken: !name,
    };
}

function pictures(model: PictureModel | null, connections: Connection[]): Job {
    const job = { key: 'pictures' as const, label: 'Pictures' };

    if (!model) {
        return {
            ...job,
            by: 'Off',
            about: connections.some(canMakePictures)
                ? 'Pick a model and your nanos can make and change pictures.'
                : 'Your providers can’t make any. OpenRouter, OpenAI, Google Gemini, xAI or a ChatGPT plan can.',
        };
    }

    const connection = connections.find(({ id }) => id === model.connection_id);

    if (!connection) {
        return { ...job, by: model.name, about: 'Its connection is gone.', is_broken: true };
    }

    return {
        ...job,
        by: model.name,
        about: planNeeds(model.need) ?? 'Your nanos make and change pictures when you ask.',
        terms: wherePicturesGo(connection, model.name),
    };
}

/** A plan covers less than many expect, so it says so where it matters. */
function why(connections: Connection[], what: string): string {
    return connections.some(({ provider }) => provider === 'chat_gpt')
        ? ` OpenAI doesn’t let other apps use a ChatGPT plan ${what}.`
        : '';
}

function dictation({ listens, listener, gone }: Voice, connections: Connection[]): Job {
    const job = { key: 'dictation' as const, label: 'Dictation' };

    if (listens === 'off') {
        return { ...job, by: 'Off', about: 'You turned it off.', has_no_model: true };
    }

    if (listens === 'model' && gone) {
        return { ...job, by: gone, about: 'Its connection is gone.', is_broken: true };
    }

    if (listens === 'model' && listener) {
        return {
            ...job,
            by: listener.name,
            about: 'Turns what you say into text.',
            terms: whereSoundGoes(listener),
        };
    }

    return {
        ...job,
        by: 'This browser',
        about: `Turns what you say into text, free.${why(connections, 'for sound, so this and the next two work without it')}`,
        has_no_model: listens === 'browser',
        terms: whereSoundGoes(null),
    };
}

function aloud({ aloud: { speaks, speaker, gone } }: Voice): Job {
    const job = { key: 'aloud' as const, label: 'Reading aloud' };

    if (speaks === 'off') {
        return { ...job, by: 'Off', about: 'You turned it off.', has_no_model: true };
    }

    if (speaks === 'model' && gone) {
        return { ...job, by: gone, about: 'Its connection is gone.', is_broken: true };
    }

    if (speaks === 'model' && speaker) {
        return {
            ...job,
            by: speaker.name,
            about: 'Reads answers to you.',
            terms: whereTextGoes(speaker),
        };
    }

    return {
        ...job,
        by: 'This device’s own voice',
        about: 'Reads answers to you, free.',
        has_no_model: speaks === 'device',
    };
}

function talking({ listens, gone: deaf, aloud, live: { model, gone } }: Voice): Job {
    const { speaks, gone: mute } = aloud;
    const job = { key: 'talking' as const, label: 'Voice chat' };

    if (gone) {
        return { ...job, by: gone, about: 'Its connection is gone.', is_broken: true };
    }

    if (model) {
        return {
            ...job,
            by: model.name,
            about: 'Answers at once, and you can interrupt it.',
            terms: whereTalkGoes(model),
        };
    }

    if ((listens === 'model' && deaf) || (speaks === 'model' && mute)) {
        return {
            ...job,
            by: 'The two above',
            about: 'It can’t start while one of them has no connection.',
            is_broken: true,
        };
    }

    return listens === 'off' || speaks === 'off'
        ? {
              ...job,
              by: 'Off',
              about: 'It needs dictation and reading aloud, or a real-time model.',
          }
        : {
              ...job,
              by: 'The two above',
              about: 'Answers a few seconds after you pause. A real-time model from OpenRouter answers at once, and costs more.',
          };
}
