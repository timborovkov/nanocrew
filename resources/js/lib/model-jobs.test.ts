import { expect, test } from 'bun:test';

import { modelJobs, whatPlanLeavesOut } from '@/lib/model-jobs';
import type { Connection, MainModel, PictureModel, Voice } from '@/lib/types';

type Listener = NonNullable<Voice['listener']>;

const plan = { id: 1, provider: 'chat_gpt', label: 'ChatGPT' } as Connection;
const mainModel: MainModel = {
    connection_id: 1,
    name: 'gpt',
    server: null,
    server_is_closed: false,
    effort: null,
};
const voice = {
    listens: 'model',
    listener: null,
    gone: null,
    aloud: { speaks: 'model', speaker: null, gone: null },
    live: { model: null, gone: null },
} as unknown as Voice;
const pictures: PictureModel = { connection_id: 1, name: 'gpt-image-2', need: 'sign_in' };

function by(jobs: ReturnType<typeof modelJobs>) {
    return Object.fromEntries(jobs.map((job) => [job.key, job.by]));
}

test('a ChatGPT plan alone leaves nothing to pick', () => {
    const jobs = modelJobs({ connections: [plan], mainModel, pictureModel: pictures, voice });

    expect(by(jobs)).toEqual({
        thinking: 'gpt',
        pictures: 'gpt-image-2',
        dictation: 'This browser',
        aloud: 'This device',
        talking: 'The two above',
    });
    // What's missing, and what a plan never covers...
    expect(jobs[1]?.problem).toContain('sign in to Codex');
    expect(whatPlanLeavesOut(jobs, [plan])).toContain('ChatGPT plan for sound');
    expect(whatPlanLeavesOut(jobs, [])).toBeUndefined();
});

test('this server listens before the browser does', () => {
    const listener = { id: 'here/tinyasr', provider: null, name: 'TinyASR' } as Listener;
    const jobs = (changes: Partial<Voice>) =>
        modelJobs({
            connections: [plan],
            mainModel,
            pictureModel: null,
            voice: { ...voice, ...changes },
        });

    const here = jobs({ listener });
    expect(here[2]).toMatchObject({ by: 'TinyASR' });
    expect(here[2]?.terms).toContain('on this server');
    expect(whatPlanLeavesOut(here, [plan])).toContain('this server and your device');

    const gone = jobs({ listens: 'server', gone: 'TinyASR' });
    expect(gone[2]).toMatchObject({ is_broken: true });
    expect(gone[2]?.problem).toContain('This server can’t');
    expect(gone[4]).toMatchObject({ is_broken: true });
});

test('has no model to pick where they chose to do without', () => {
    const jobs = modelJobs({
        connections: [plan],
        mainModel,
        pictureModel: null,
        voice: { ...voice, listens: 'browser', aloud: { ...voice.aloud, speaks: 'off' } },
    });

    expect(jobs.filter((job) => job.has_no_model).map((job) => job.key)).toEqual([
        'dictation',
        'aloud',
    ]);
});

test('a voice chat breaks with what it needs', () => {
    const jobs = modelJobs({
        connections: [plan],
        mainModel,
        pictureModel: null,
        voice: { ...voice, gone: 'whisper' },
    });

    expect(jobs.filter((job) => job.is_broken).map((job) => job.key)).toEqual([
        'dictation',
        'talking',
    ]);
});

test('says when a job has nobody', () => {
    const jobs = modelJobs({
        connections: [],
        mainModel: { ...mainModel, connection_id: null, name: null },
        pictureModel: { ...pictures, connection_id: null, need: null },
        voice: { ...voice, listens: 'off' },
    });

    expect(jobs.filter((job) => job.is_broken).map((job) => job.key)).toEqual([
        'thinking',
        'pictures',
    ]);
    expect(by(jobs)).toMatchObject({ thinking: 'None', dictation: 'Off', talking: 'Off' });
});
