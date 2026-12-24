import { useEffect, useEffectEvent } from 'react';

import { watchBack } from '@/lib/back';

/** Put it in something that covers the page, so Back on a phone closes that and stays on the page. */
export default function BackCloses({ onBack }: { onBack: () => void }) {
    const close = useEffectEvent(onBack);

    useEffect(() => watchBack(() => close()), []);

    return null;
}

interface DialogBackProps {
    /** For a dialog where Escape does something else. */
    onBack?: () => void;
}

/** What Back does in a dialog: the same as Escape, which also closes a list in it first. */
export function DialogBack({ onBack }: DialogBackProps) {
    return (
        <BackCloses
            onBack={() => {
                if (onBack) {
                    onBack();

                    return;
                }

                const escape = { key: 'Escape', bubbles: true, cancelable: true };

                document.activeElement?.dispatchEvent(new KeyboardEvent('keydown', escape));
            }}
        />
    );
}
