import { useEffect, useEffectEvent } from 'react';

interface Watcher {
    onclose: (() => void) | null;
    destroy: () => void;
}

/** What Android's Back asks. It isn't in every browser, but it's where there is a Back button. */
type Watching = { CloseWatcher?: new () => Watcher };

/** Put it in something that covers the page, so Back on a phone closes that and stays on the page. */
export default function BackCloses({ onBack }: { onBack: () => void }) {
    const close = useEffectEvent(onBack);

    useEffect(() => {
        const Watch = (window as Watching).CloseWatcher;

        // It also takes Escape, which a page with a real keyboard sees to by itself...
        if (!Watch || !matchMedia('(pointer: coarse)').matches) {
            return undefined;
        }

        let watcher: Watcher | undefined;

        const watch = () => {
            watcher = new Watch();
            watcher.onclose = () => {
                // It works once, and what's on top may be a list that opened from here...
                watch();
                close();
            };
        };

        watch();

        return () => watcher?.destroy();
    }, []);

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
