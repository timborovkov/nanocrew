import type { VisitOptions } from '@inertiajs/core';
import { router } from '@inertiajs/react';

import ConfirmButton from '@/components/ConfirmButton';
import { Button } from '@/components/ui/button';
import type { Computer, Nano } from '@/lib/types';
import { isStarting } from '@/lib/workspace';

interface Props {
    nano: Nano;
    computer: Computer;
    /** It can only be turned off then. */
    archived: boolean;
    busy: boolean;
    visit: VisitOptions;
    onReset: () => void;
}

/** Turns a computer on and off, or starts it over. */
export default function ComputerButtons({ nano, computer, archived, busy, visit, onReset }: Props) {
    const url = `/nanos/${nano.id}/computer`;
    const starting = isStarting(computer);

    return (
        <>
            {computer.state === 'on' && (
                <Button
                    variant="secondary"
                    disabled={busy}
                    onClick={() => router.put(url, { on: false }, visit)}
                >
                    Stop
                </Button>
            )}
            {computer.state !== 'on' && !starting && !archived && (
                <Button
                    variant="secondary"
                    disabled={busy}
                    onClick={() => router.put(url, { on: true }, visit)}
                >
                    {busy ? 'Starting…' : 'Start'}
                </Button>
            )}
            {!archived && (
                <ConfirmButton
                    label="Reset"
                    title={`Reset ${nano.name}’s computer?`}
                    action="Reset computer"
                    disabled={busy || starting}
                    onConfirm={() => router.delete(url, { ...visit, onSuccess: onReset })}
                >
                    This deletes every file on it, everything installed on it, and its screenshots.
                    Its browser is signed out everywhere. Its chat and memory stay.
                </ConfirmButton>
            )}
        </>
    );
}
