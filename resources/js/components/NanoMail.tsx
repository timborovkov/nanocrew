import { router } from '@inertiajs/react';
import { useState } from 'react';

import Choice from '@/components/Choice';
import CopyLine from '@/components/CopyLine';
import Field from '@/components/Field';
import Problem from '@/components/Problem';
import { inBackground, inTurn, orSay } from '@/lib/saves';
import type { FromOthers, Nano } from '@/lib/types';

const MODES: Record<FromOthers, { label: string; hint: string }> = {
    ignored: {
        label: 'Ignore it',
        hint: 'Only people who linked their address can write to it by email.',
    },
    kept: {
        label: 'Keep it for when it’s needed',
        hint: 'Anyone can write to it. It reads that when you ask or when its work needs it, such as a code from a site.',
    },
    wakes: {
        label: 'Get to work on it',
        hint: 'Anyone can write to it. It looks at each mail and tells you here, which uses your model. Newsletters, and mail that could be forged, only wait for it.',
    },
};

const OPTIONS = (Object.keys(MODES) as FromOthers[]).map((value) => ({
    value,
    label: MODES[value].label,
}));

/** What a nano does with mail that anyone sends to its own address. */
export default function NanoMail({ nano }: { nano: Nano }) {
    const [error, setError] = useState<string>();
    const { mail } = nano;

    if (!mail) {
        return null;
    }

    if (mail.holder) {
        return (
            <p className="text-body-sm text-muted-foreground">
                What others mail to it goes to {mail.holder}.
            </p>
        );
    }

    function save(mode: FromOthers) {
        setError(undefined);
        inTurn((done) =>
            router.patch(
                `/nanos/${nano.id}`,
                { mail: mode },
                {
                    ...inBackground,
                    ...orSay(setError),
                    optimistic: ({ nano: now }) => {
                        const known = now as Nano;

                        return { nano: { ...known, mail: known.mail && { ...known.mail, mode } } };
                    },
                    onFinish: done,
                },
            ),
        );
    }

    return (
        <div className="space-y-3">
            <Field label="Mail from others" hint={MODES[mail.mode].hint} error={error}>
                {(control) => (
                    <Choice {...control} options={OPTIONS} value={mail.mode} onChange={save} />
                )}
            </Field>
            {mail.mode !== 'ignored' && <CopyLine label="Its address" text={mail.address} />}
            <Problem text={mail.problem ?? undefined} />
        </div>
    );
}
