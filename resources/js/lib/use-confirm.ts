import { useRef, useState } from 'react';

/** Has someone show that it's them, and then does what waited for that. */
export function useConfirm() {
    /** An answer may come after they cancelled, when nothing waits any more. */
    const waiting = useRef<() => void>(undefined);
    const [open, setOpen] = useState(false);

    function onClose() {
        waiting.current = undefined;
        setOpen(false);
    }

    return {
        confirm: (then: () => void) => {
            waiting.current = then;
            setOpen(true);
        },
        dialog: {
            open,
            onClose,
            onConfirmed: () => {
                const then = waiting.current;
                onClose();
                then?.();
            },
        },
    };
}
