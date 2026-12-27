import { router } from '@inertiajs/react';
import { useState } from 'react';

import SwitchField from '@/components/SwitchField';
import { inBackground, inTurn, orSay } from '@/lib/saves';

export default function TidyingSwitch({ isOn }: { isOn: boolean }) {
    const [error, setError] = useState<string>();

    function save(tidy: boolean) {
        setError(undefined);
        inTurn((done) =>
            router.put(
                '/settings/tidying',
                { tidy },
                {
                    ...inBackground,
                    ...orSay(setError),
                    optimistic: () => ({ nanosTidy: tidy }),
                    onFinish: done,
                },
            ),
        );
    }

    return (
        <SwitchField
            label="Tidy what my nanos remember"
            hint="Costs one small request to your model for each nano that remembered something new, or two if some of it isn’t checked yet."
            error={error}
            checked={isOn}
            onChange={save}
        />
    );
}
