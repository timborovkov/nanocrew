import { Link, router, usePage } from '@inertiajs/react';
import { useState } from 'react';

import SwitchField from '@/components/SwitchField';
import VoicePicker from '@/components/VoicePicker';
import { inBackground, inTurn, orSay } from '@/lib/saves';
import type { Nano, SharedProps } from '@/lib/types';
import { whereTextGoes } from '@/lib/voices';

/** What a voice of the device is saved with, in place of a model. */
const DEVICE = 'device';

/** How one nano sounds to this person, and whether it reads its answers by itself. */
export default function NanoVoice({ nano }: { nano: Nano }) {
    const { voice } = usePage<SharedProps>().props;
    const [problem, setProblem] = useState<string>();

    if (!voice) {
        return null;
    }

    const { aloud } = voice;
    const { speaks, speaker, gone } = aloud;

    if (speaks === 'off' || gone) {
        return (
            <p className="text-body-sm text-muted-foreground">
                {gone ? 'The model that reads aloud is gone.' : 'Reading aloud is off.'}{' '}
                <Link href="/settings/voice" className="text-link hover:underline">
                    Change it in Settings
                </Link>
            </p>
        );
    }

    const model = speaker?.model ?? DEVICE;
    const own = speaker ? aloud.voice : aloud.device_voice;

    function save(changes: Partial<Omit<Nano, 'mail'>>, told?: string) {
        setProblem(undefined);
        inTurn((done) =>
            router.patch(
                `/nanos/${nano.id}`,
                { ...changes, told },
                {
                    ...inBackground,
                    ...orSay(setProblem),
                    optimistic: () => ({ nano: { ...nano, ...changes } }),
                    onFinish: done,
                },
            ),
        );
    }

    return (
        <>
            <VoicePicker
                label="Voice"
                aloud={aloud}
                // One of another model doesn't exist here...
                value={nano.voice_model === model ? nano.voice : null}
                inherited={own}
                fallback={(usual) => {
                    const name = own ?? usual;

                    return name ? `Same as my account (${name})` : 'Same as my account';
                }}
                onChange={(next) =>
                    save({ voice: next, voice_model: next === null ? null : model })
                }
            />
            <SwitchField
                label="Read answers aloud by itself"
                hint={`Only while its chat is open. ${speaker ? whereTextGoes(speaker) : 'Your device reads them, for free.'}`}
                error={problem}
                checked={nano.reads_aloud}
                onChange={(next) => save({ reads_aloud: next }, next ? speaker?.id : undefined)}
            />
        </>
    );
}
