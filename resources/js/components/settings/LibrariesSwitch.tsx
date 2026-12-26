import { router } from '@inertiajs/react';
import { useState } from 'react';

import SwitchField from '@/components/SwitchField';
import { inBackground, inTurn, orSay } from '@/lib/saves';

export default function LibrariesSwitch({ isOn }: { isOn: boolean }) {
    const [error, setError] = useState<string>();

    function save(loads: boolean) {
        setError(undefined);
        inTurn((done) =>
            router.put(
                '/settings/artifacts',
                { loads_libraries: loads },
                {
                    ...inBackground,
                    ...orSay(setError),
                    optimistic: () => ({ loadsLibraries: loads }),
                    onFinish: done,
                },
            ),
        );
    }

    return (
        <SwitchField
            label="Load libraries and fonts from other sites"
            hint="For everyone here, and for shared links. While this is off, nanos write everything into the artifact itself, and ones that already use a library may look unfinished or not work."
            error={error}
            checked={isOn}
            onChange={save}
        />
    );
}
