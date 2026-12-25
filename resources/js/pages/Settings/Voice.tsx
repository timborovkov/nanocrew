import { Head, Link, router, usePage } from '@inertiajs/react';
import { useEffect, useState } from 'react';

import Choice from '@/components/Choice';
import Field from '@/components/Field';
import ModelPicker from '@/components/models/ModelPicker';
import SwitchField from '@/components/SwitchField';
import { learnPlace } from '@/lib/dictation';
import { inBackground, inTurn, orSay } from '@/lib/saves';
import type { SharedProps, Voice as VoiceCard } from '@/lib/types';
import { whereSoundGoes } from '@/lib/voices';

const LISTENERS: { value: VoiceCard['listens']; label: string }[] = [
    { value: 'model', label: 'A model' },
    { value: 'browser', label: 'This browser' },
    { value: 'off', label: 'Off' },
];

export default function Voice() {
    const { voice, userId } = usePage<SharedProps>().props;

    useEffect(() => {
        if (voice && userId) {
            learnPlace(userId, voice);
        }
    }, [voice, userId]);

    return (
        <section aria-labelledby="dictation" className="space-y-4">
            <Head title="Voice" />
            <div>
                <h2 id="dictation" className="mb-1 text-heading3 font-medium">
                    Dictation
                </h2>
                <p className="text-body text-muted-foreground">
                    Speak a message instead of typing it, with the microphone in the message box.
                </p>
            </div>
            {!window.isSecureContext && (
                <p className="rounded-xl border px-4 py-3 text-body">
                    Browsers only allow the microphone over HTTPS or on this computer itself, so it
                    doesn’t work at this address.
                </p>
            )}
            {voice && <Dictation voice={voice} />}
        </section>
    );
}

function Dictation({ voice }: { voice: VoiceCard }) {
    const { listens, sends_at_once } = voice;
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
                        options={LISTENERS}
                        onChange={(next) => save({ listens: next })}
                    />
                )}
            </Field>
            {listens === 'model' && <ModelChoice voice={voice} />}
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
