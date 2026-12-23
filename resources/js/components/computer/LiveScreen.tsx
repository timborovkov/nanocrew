import { useState } from 'react';

import Screen from '@/components/computer/Screen';
import TakeControl from '@/components/computer/TakeControl';
import { Button } from '@/components/ui/button';
import { Spinner } from '@/components/ui/spinner';
import { usePageVisible } from '@/lib/screen';
import type { Ending } from '@/lib/screen';
import type { Nano } from '@/lib/types';

interface Props {
    nano: Nano;
    /** Whether its owner has control. */
    using: boolean;
    onUse: (using: boolean) => void;
}

/** What a nano's browser shows, with a button to use it. */
export default function LiveScreen({ nano, using, onUse }: Props) {
    const visible = usePageVisible();
    const [open, setOpen] = useState(false);
    const [ending, setEnding] = useState<Ending | null>(null);

    function changeControl(next: boolean) {
        onUse(next);
        setOpen(false);
        setEnding(null);
    }

    return (
        <figure className="overflow-hidden rounded-xl border bg-muted">
            <div className="relative flex aspect-8/5 items-center justify-center">
                {visible && !using && !ending && (
                    <Screen
                        label={`${nano.name}’s screen`}
                        nanoId={nano.id}
                        control={false}
                        className="absolute inset-0"
                        onOpen={() => setOpen(true)}
                        onEnd={(next) => {
                            setOpen(false);
                            setEnding(next);
                        }}
                    />
                )}
                {!open && !ending && <Spinner aria-label="Connecting" />}
                {ending && (
                    <div className="space-y-2 p-4 text-center text-body-sm text-muted-foreground">
                        <p>{ending.reason}</p>
                        <Button variant="secondary" onClick={() => setEnding(null)}>
                            Show again
                        </Button>
                    </div>
                )}
            </div>
            <figcaption className="flex items-center gap-2 border-t bg-card px-3 py-2 text-label text-muted-foreground">
                <span className="min-w-0 flex-1">
                    {nano.archived_at
                        ? 'You can only look.'
                        : 'Live. Take control to use it yourself.'}
                </span>
                {!nano.archived_at && (
                    <TakeControl nano={nano} variant="secondary" onChange={changeControl} />
                )}
            </figcaption>
        </figure>
    );
}
