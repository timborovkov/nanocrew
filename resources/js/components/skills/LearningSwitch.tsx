import { router } from '@inertiajs/react';
import { useState } from 'react';

import SwitchField from '@/components/SwitchField';
import { inBackground, inTurn, orSay } from '@/lib/saves';

export default function LearningSwitch({ isOn }: { isOn: boolean }) {
    const [error, setError] = useState<string>();

    function save(learn: boolean) {
        setError(undefined);
        inTurn((done) =>
            router.put(
                '/settings/learning',
                { learn },
                {
                    ...inBackground,
                    ...orSay(setError),
                    optimistic: () => ({ nanosLearn: learn }),
                    onFinish: done,
                },
            ),
        );
    }

    return (
        <SwitchField
            label="Nanos learn by themselves"
            hint="When a chat goes quiet, its nano looks back at it. What you corrected, and ways of working it found, it keeps as skills and memories, and says so in the chat. Looking back costs a request or a few."
            error={error}
            checked={isOn}
            onChange={save}
        />
    );
}
