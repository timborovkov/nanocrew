import { router, usePage } from '@inertiajs/react';
import { useEffect, useState } from 'react';

import { PlayButtons, ListenProblem } from '@/components/chat/Listen';
import Choice from '@/components/Choice';
import Field from '@/components/Field';
import { Input } from '@/components/ui/input';
import { stopReadingIn, useAloud } from '@/lib/aloud';
import { chooseVoice, deviceVoices } from '@/lib/player';
import type { Aloud } from '@/lib/types';
import type { KnownVoices } from '@/lib/voices';
import { keepVoices, voiceName } from '@/lib/voices';

interface Props {
    label: string;
    hint?: string;
    error?: string;
    aloud: Aloud;
    /** The one they picked here, if any. */
    value: string | null;
    /** The one that counts if they pick none here, if they picked that somewhere else. */
    inherited?: string | null;
    /** What it's called to pick none, with the voice that's used then. */
    fallback: (voice: string | undefined) => string;
    onChange: (voice: string | null) => void;
}

/** No voice is called this. An empty value would look like nothing is chosen. */
const NONE = ':none';
/** Where the samples are, so that they stop when the picker goes away. */
const SAMPLES = 'samples';

/** Picks a voice of whatever reads aloud now, and lets them hear it. */
export default function VoicePicker(props: Props) {
    return props.aloud.speaker ? <ModelVoices {...props} /> : <DeviceVoices {...props} />;
}

/** The page has them in an optional prop `voices`. */
function ModelVoices({ aloud, value, ...props }: Props) {
    const { voices: sent } = usePage<{ voices?: string[] }>().props;
    const model = aloud.speaker?.id;
    const [known, setKnown] = useState<KnownVoices>({ model, voices: sent });
    const { voices } = keepVoices(known, model, sent);

    if (known.model !== model || known.voices !== voices) {
        setKnown({ model, voices });
    }

    // Another model has others...
    useEffect(() => {
        router.reload({ only: ['voices'] });
    }, [model]);

    if (voices?.length === 0) {
        return <TypedVoice {...props} value={value} />;
    }

    return (
        <ListedVoices
            {...props}
            value={value}
            voices={(voices ?? []).map((id) => ({ value: id, label: voiceName(id) }))}
            usual={aloud.usual_voice ?? voices?.[0]}
            onDevice={false}
        />
    );
}

function DeviceVoices({ aloud: _, ...props }: Props) {
    const [voices, setVoices] = useState<SpeechSynthesisVoice[]>();

    useEffect(() => {
        let isHere = true;
        void deviceVoices().then((found) => isHere && setVoices(found));

        return () => {
            isHere = false;
        };
    }, []);

    if (voices?.length === 0) {
        return (
            <p className="rounded-xl border px-4 py-3 text-body">
                This browser has no voice of its own. Pick a model instead, or try another browser.
            </p>
        );
    }

    return (
        <ListedVoices
            {...props}
            voices={(voices ?? []).map(({ name, lang }) => ({
                value: name,
                label: `${name} (${lang})`,
            }))}
            usual={chooseVoice(voices ?? [], null, navigator.language)?.name}
            onDevice
        />
    );
}

interface ListedProps extends Omit<Props, 'aloud'> {
    voices: { value: string; label: string }[];
    /** The one that's used if they pick none. */
    usual?: string;
    onDevice: boolean;
}

function ListedVoices({
    label,
    hint,
    error,
    value,
    inherited = null,
    fallback,
    voices,
    usual,
    onDevice,
    onChange,
}: ListedProps) {
    const isKnown = value === null || voices.some((voice) => voice.value === value);

    return (
        <Field label={label} hint={hint} error={error}>
            {(control) => (
                <WithSample voice={value ?? inherited} onDevice={onDevice}>
                    <Choice
                        {...control}
                        value={value ?? NONE}
                        options={[
                            { value: NONE, label: fallback(usual && voiceName(usual)) },
                            // Still loading, or on their other device...
                            ...(isKnown ? [] : [{ value, label: voiceName(value) }]),
                            ...voices,
                        ]}
                        onChange={(next) => onChange(next === NONE ? null : next)}
                    />
                </WithSample>
            )}
        </Field>
    );
}

/** For a server of their own, which doesn't say what it has. */
function TypedVoice({
    label,
    hint,
    error,
    value,
    inherited = null,
    onChange,
}: Omit<Props, 'aloud'>) {
    const [text, setText] = useState(value ?? '');

    return (
        <Field label={label} hint={hint ?? 'The name your server has for it.'} error={error}>
            {(control) => (
                <WithSample voice={text.trim() || inherited} onDevice={false}>
                    <Input
                        {...control}
                        autoComplete="off"
                        maxLength={200}
                        value={text}
                        onChange={({ target }) => setText(target.value)}
                        onBlur={() => onChange(text.trim() || null)}
                    />
                </WithSample>
            )}
        </Field>
    );
}

interface SampleProps {
    voice: string | null;
    onDevice: boolean;
    children: React.ReactNode;
}

function WithSample({ voice, onDevice, children }: SampleProps) {
    const key = voice ?? NONE;
    const playing = useAloud(SAMPLES, key);

    useEffect(() => () => stopReadingIn(SAMPLES), [key]);

    return (
        <>
            <div className="flex items-center gap-1">
                <div className="min-w-0 flex-1">{children}</div>
                <PlayButtons
                    reading={{ place: SAMPLES, key, sample: { voice, onDevice } }}
                    label="Listen to a sample"
                />
            </div>
            {playing?.step === 'problem' && <ListenProblem playing={playing} />}
        </>
    );
}
