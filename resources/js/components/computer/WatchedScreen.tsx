import { useState } from 'react';

import Screen from '@/components/computer/Screen';
import { Button } from '@/components/ui/button';
import { Spinner } from '@/components/ui/spinner';
import type { Ending, ScreenKind, useEnding } from '@/lib/screen';

interface Props {
    label: string;
    nanoId: number;
    screen: ScreenKind;
    /** The subagent whose desktop it is, if it isn’t the nano’s. */
    subagentId?: number;
    connection: ReturnType<typeof useEnding>;
    /** Why there’s nothing to see, if that’s so. */
    ending: Ending | null;
    /** Whether to connect to it now. */
    wanted: boolean;
}

/** What a screen shows right now, only to watch. */
export default function WatchedScreen({
    label,
    nanoId,
    screen,
    subagentId,
    connection,
    ending,
    wanted,
}: Props) {
    const [open, setOpen] = useState(false);

    return (
        <div className="relative flex aspect-8/5 items-center justify-center">
            {wanted && !ending && (
                <Screen
                    label={label}
                    nanoId={nanoId}
                    screen={screen}
                    subagentId={subagentId}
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
    );
}
