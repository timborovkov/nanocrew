import { Head, Link, router, usePage } from '@inertiajs/react';
import { useEffect, useState } from 'react';

import Intro from '@/components/settings/Intro';
import Languages from '@/components/settings/Languages';
import Setting from '@/components/settings/Setting';
import Choice from '@/components/Choice';
import Field from '@/components/Field';
import ModelPicker from '@/components/models/ModelPicker';
import SwitchField from '@/components/SwitchField';
import VoicePicker from '@/components/VoicePicker';
import { learnPlace } from '@/lib/transcribe';
import { inBackground, inTurn, orSay } from '@/lib/saves';
import type { Aloud, Live, SharedProps, SpokenLanguages, Voice as VoiceCard } from '@/lib/types';
import { whereSoundGoes, whereTalkGoes, whereTextGoes } from '@/lib/voices';

const LISTENERS: { value: VoiceCard['listens']; label: string }[] = [
    { value: 'model', label: 'A model' },
    { value: 'server', label: 'This server' },
    { value: 'browser', label: 'This browser' },
    { value: 'off', label: 'Off' },
];

export default function Voice({ languages }: { languages: SpokenLanguages | null }) {
    const { voice, userId } = usePage<SharedProps>().props;

    useEffect(() => {
        if (voice && userId) {
            learnPlace(userId, voice);
        }
    }, [voice, userId]);

    return (
        <>
            <Head title="Voice" />
            <Intro>Talk with your nanos, and have them read to you.</Intro>
            <Setting
                id="dictation"
                title="Dictation"
                about="Speak a message instead of typing it, with the microphone in the message box."
                className="space-y-4"
            >
                {!window.isSecureContext && (
                    <p className="rounded-xl border px-4 py-3 text-body">
                        Browsers only allow the microphone over HTTPS or on this computer itself, so
                        it doesn’t work at this address.
                    </p>
                )}
                {voice && <Dictation voice={voice} />}
            </Setting>
            {languages && <Languages languages={languages} />}
            <Setting
                id="aloud"
                title="Reading aloud"
                about="Listen to an answer with the play button beside it. To have a nano read its answers by itself, open its profile."
                className="space-y-4"
            >
                {voice && <ReadingAloud aloud={voice.aloud} />}
            </Setting>
            <Setting
                id="talking"
                title="Voice chat"
                about="Talk with a nano instead of typing. With the two models above it answers a few seconds after you pause. A real-time model answers at once and lets you interrupt it, and costs more."
                className="space-y-4"
            >
                {voice && <Talking live={voice.live} />}
            </Setting>
        </>
    );
}

function Dictation({ voice }: { voice: VoiceCard }) {
    const { listens, listener, has_server, sends_at_once } = voice;
    const options = LISTENERS.filter(
        ({ value }) => value !== 'server' || has_server || listens === 'server',
    );
    const [problem, setProblem] = useState<string>();

    function save(changes: Partial<Pick<VoiceCard, 'listens' | 'sends_at_once'>>) {
        setProblem(undefined);
        inTurn((done) =>
            router.patch('/settings/voice', changes, {
                ...inBackground,
                ...orSay(setProblem),
                optimistic: () => ({ voice: { ...voice, ...changes } }),
                onFinish: done,
            }),
        );
    }

    return (
        <>
            <Field label="Turn speech into text with" error={problem}>
                {(control) => (
                    <Choice
                        {...control}
                        value={listens}
                        options={options}
                        onChange={(next) => save({ listens: next })}
                    />
                )}
            </Field>
            {listens === 'model' && <ModelChoice voice={voice} />}
            {listens === 'server' && listener?.provider === null && (
                <About>{whereSoundGoes(listener)}</About>
            )}
            {listens === 'server' && !has_server && (
                <p role="alert" className="rounded-xl border px-4 py-3 text-body">
                    This server can’t write down speech any more, so nothing listens. Pick something
                    else.
                </p>
            )}
            {listens === 'browser' && <About>{whereSoundGoes(null)}</About>}
            {listens !== 'off' && (
                <SwitchField
                    label="Send right away"
                    hint="Sends what you said without showing it to you first."
                    checked={sends_at_once}
                    onChange={(next) => save({ sends_at_once: next })}
                />
            )}
        </>
    );
}

const READERS: { value: Aloud['speaks']; label: string }[] = [
    { value: 'model', label: 'A model' },
    { value: 'device', label: 'This device’s own voice' },
    { value: 'off', label: 'Off' },
];

/** What can be changed about reading aloud, by the server's names. */
interface Changes {
    speaks?: Aloud['speaks'];
    speaker_voice?: string | null;
    device_voice?: string | null;
}

function ReadingAloud({ aloud }: { aloud: Aloud }) {
    const { voice } = usePage<SharedProps>().props;
    const { speaks, speaker, gone } = aloud;
    const isDevice = speaks === 'device' || (speaks === 'model' && !speaker && !gone);
    const [problem, setProblem] = useState<string>();

    function save(changes: Changes, shown: Partial<Aloud>) {
        setProblem(undefined);
        inTurn((done) =>
            router.patch(
                '/settings/voice',
                { ...changes },
                {
                    ...inBackground,
                    ...orSay(setProblem),
                    optimistic: () => ({ voice: { ...voice, aloud: { ...aloud, ...shown } } }),
                    onError: (errors) => setProblem(errors.speaker_voice ?? errors.device_voice),
                    onFinish: done,
                },
            ),
        );
    }

    return (
        <>
            <Field label="Read answers with" error={problem}>
                {(control) => (
                    <Choice
                        {...control}
                        value={speaks}
                        options={READERS}
                        onChange={(next) => save({ speaks: next }, { speaks: next })}
                    />
                )}
            </Field>
            {speaks === 'model' && <SpeakerChoice aloud={aloud} />}
            {speaker && (
                <VoicePicker
                    label="Voice"
                    aloud={aloud}
                    value={aloud.voice}
                    fallback={(usual) => (usual ? `Automatic: ${usual}` : 'Automatic')}
                    onChange={(next) => save({ speaker_voice: next }, { voice: next })}
                />
            )}
            {isDevice && (
                <VoicePicker
                    label="Voice"
                    hint="These come with this phone or computer. They’re free, and nothing leaves it."
                    aloud={{ ...aloud, speaker: null }}
                    value={aloud.device_voice}
                    fallback={(usual) => (usual ? `Automatic: ${usual}` : 'Automatic')}
                    onChange={(next) => save({ device_voice: next }, { device_voice: next })}
                />
            )}
        </>
    );
}

function SpeakerChoice({ aloud: { speaker, gone } }: { aloud: Aloud }) {
    const picked = speaker?.picked ? speaker : null;

    return (
        <>
            <ModelPicker
                label="Text-to-speech model"
                url="/settings/voice/speaker"
                groups="speakerGroups"
                connectionId={picked?.connection_id ?? null}
                model={picked?.model ?? gone}
                fallback={speaker && !picked ? `Automatic: ${speaker.name}` : 'Automatic'}
            />
            {speaker && <About>{whereTextGoes(speaker)}</About>}
            {gone && (
                <p role="alert" className="rounded-xl border px-4 py-3 text-body">
                    The connection for {gone} is gone, so nothing is read aloud. Pick another model.
                </p>
            )}
            {!speaker && !gone && (
                <About>
                    None of your connections can speak, so your device reads. Connect OpenRouter,
                    xAI, Gemini or your own server in{' '}
                    <Link href="/settings/models" className="text-link hover:underline">
                        Models
                    </Link>
                    .
                </About>
            )}
        </>
    );
}

function Talking({ live: { model, gone } }: { live: Live }) {
    return (
        <>
            <ModelPicker
                label="Real-time model"
                url="/settings/voice/live"
                groups="liveGroups"
                connectionId={model?.connection_id ?? null}
                model={model?.model ?? gone}
                fallback="None: use the two models above"
            />
            {model && <About>{whereTalkGoes(model)}</About>}
            {gone && (
                <p role="alert" className="rounded-xl border px-4 py-3 text-body">
                    The connection for {gone} is gone, so you can’t start a voice chat. Pick another
                    model, or none.
                </p>
            )}
            {!model && !gone && (
                <About>
                    These models need OpenRouter, connected in{' '}
                    <Link href="/settings/models" className="text-link hover:underline">
                        Models
                    </Link>
                    .
                </About>
            )}
        </>
    );
}

function ModelChoice({ voice: { listener, gone } }: { voice: VoiceCard }) {
    const picked = listener?.picked ? listener : null;

    return (
        <>
            <ModelPicker
                label="Dictation model"
                url="/settings/voice/model"
                connectionId={picked?.connection_id ?? null}
                model={picked?.model ?? gone}
                fallback={listener && !picked ? `Automatic: ${listener.name}` : 'Automatic'}
            />
            {listener && <About>{whereSoundGoes(listener)}</About>}
            {gone && (
                <p role="alert" className="rounded-xl border px-4 py-3 text-body">
                    The connection for {gone} is gone, so nothing listens. Pick another model.
                </p>
            )}
            {!listener && !gone && (
                <About>
                    None of your connections can listen, so it’s up to your browser. Connect
                    OpenRouter, OpenAI, xAI, Gemini or your own server in{' '}
                    <Link href="/settings/models" className="text-link hover:underline">
                        Models
                    </Link>
                    .
                </About>
            )}
        </>
    );
}

function About({ children }: { children: React.ReactNode }) {
    return (
        <p className="rounded-xl border px-4 py-3 text-body text-muted-foreground">{children}</p>
    );
}
