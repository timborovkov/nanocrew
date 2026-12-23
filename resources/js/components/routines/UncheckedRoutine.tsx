import { useForm } from '@inertiajs/react';
import type { MouseEvent } from 'react';

import { Button } from '@/components/ui/button';
import { reveal } from '@/lib/reveal';
import { UNTIL_CHECKED } from '@/lib/routines';
import { ifOffline, inBackground } from '@/lib/saves';
import type { ApprovalMode, Routine } from '@/lib/types';

interface Props {
    routine: Routine;
    mode: ApprovalMode;
}

/** What a nano or someone else wrote that may be a stranger's idea, for its owner to vouch for. */
export default function UncheckedRoutine({ routine, mode }: Props) {
    const { id, name, instruction } = routine;
    const { transform, post, processing, errors, setError } = useForm({ instruction: '' });

    function vouch(event: MouseEvent<HTMLButtonElement>) {
        const editor = event.currentTarget.closest<HTMLElement>('[data-routine-editor]');

        // The saved words shown here, and not what's being typed below...
        transform(() => ({ name, instruction }));
        post(`/routines/${id}/vouch`, {
            ...inBackground,
            ...ifOffline((reason) => setError('instruction', reason)),
            onSuccess: () => editor?.focus(),
        });
    }

    return (
        <section
            aria-label="Not checked"
            className="space-y-3 rounded-lg bg-muted px-3 py-3 text-body-sm"
        >
            <p className="text-muted-foreground">
                {routine.by_nano
                    ? 'Nobody checked this. The nano wrote it after reading something from outside, such as a web page, or from someone else.'
                    : 'You haven’t checked this. Someone else wrote it before you took it over.'}{' '}
                {UNTIL_CHECKED[mode]}
            </p>
            <div className="space-y-1 wrap-anywhere">
                <p className="font-medium">{reveal(name)}</p>
                <p className="whitespace-pre-wrap">{reveal(instruction)}</p>
            </div>
            {errors.instruction && (
                <p role="alert" className="text-destructive">
                    {errors.instruction}
                </p>
            )}
            <Button variant="secondary" size="sm" disabled={processing} onClick={vouch}>
                Looks right
            </Button>
        </section>
    );
}
