import { useState } from 'react';
import type { ReactNode } from 'react';

import Screen from '@/components/computer/Screen';
import TakeControl from '@/components/computer/TakeControl';
import { Button } from '@/components/ui/button';
import { Spinner } from '@/components/ui/spinner';
import { DESKTOP_CLOSED, useEnding, usePageVisible } from '@/lib/screen';
import type { Ending, ScreenKind } from '@/lib/screen';
import type { Nano } from '@/lib/types';

interface Props {
    nano: Nano;
    screen: ScreenKind;
    /** Whether the computer is on. */
    on: boolean;
    /** Whether its owner has control. */
    using: boolean;
    onUse: (using: boolean) => void;
    /** More to do with it, beside its button. */
    children?: ReactNode;
}

function aboutScreen(nano: Nano, screen: ScreenKind, ending: Ending | null) {
    if (nano.archived_at) {
        return 'You can only look.';
    }

    if (ending?.closed) {
        return 'For files, documents and a terminal.';
    }

    return screen === 'desktop' ? 'Live desktop' : 'Live browser';
}

/** What a nano's browser or desktop shows, with a button to use it. */
export default function LiveScreen({ nano, screen, on, using, onUse, children }: Props) {
    const visible = usePageVisible();
    const [open, setOpen] = useState(false);
    const connection = useEnding(visible && on && !using);
    const ending = on || using ? connection.ending : DESKTOP_CLOSED;

    function changeControl(next: boolean) {
        onUse(next);
        setOpen(false);
        connection.retry();
    }

    return (
        <figure className="overflow-hidden rounded-xl border bg-muted">
            <div className="relative flex aspect-8/5 items-center justify-center">
                {visible && !using && !ending && (
                    <Screen
                        label={
                            screen === 'desktop'
                                ? `${nano.name}’s desktop`
                                : `${nano.name}’s screen`
                        }
                        nanoId={nano.id}
                        screen={screen}
                        control={false}
                        className="absolute inset-0"
                        onOpen={() => {
                            connection.opened();
                            setOpen(true);
                        }}
                        onEnd={(next) => {
                            setOpen(false);
                            connection.ended(next);
                        }}
                    />
                )}
                {!open && !ending && <Spinner aria-label="Connecting" />}
                {ending && (
                    <div className="space-y-2 p-4 text-center text-body-sm text-muted-foreground">
                        <p>{ending.reason}</p>
                        {!ending.closed && (
                            <Button variant="secondary" onClick={connection.retry}>
                                Show again
                            </Button>
                        )}
                    </div>
                )}
            </div>
            <figcaption className="flex items-center gap-2 border-t bg-card px-3 py-2 text-label text-muted-foreground">
                <span className="min-w-0 flex-1">{aboutScreen(nano, screen, ending)}</span>
                {children}
                {!nano.archived_at && (
                    <TakeControl
                        nano={nano}
                        screen={screen}
                        label={ending?.closed ? 'Open desktop' : undefined}
                        variant="secondary"
                        onChange={changeControl}
                    />
                )}
            </figcaption>
        </figure>
    );
}
