import { useForm } from '@inertiajs/react';
import type { MouseEvent } from 'react';

import Problem from '@/components/Problem';
import { Button } from '@/components/ui/button';
import { reveal } from '@/lib/reveal';
import { askedFor, listEvents, takesEvents, UNTIL_CHECKED } from '@/lib/routines';
import { ifOffline, inBackground } from '@/lib/saves';
import type { ApprovalMode, Routine } from '@/lib/types';

interface Props {
    routine: Routine;
    mode: ApprovalMode;
}

/** What may be a stranger's idea, someone else's or another nano's, for its owner to read and vouch for. */
export default function UncheckedRoutine({ routine, mode }: Props) {
    const { id, name, instruction, only_when, github_events: github, check } = routine;
    const { transform, post, processing, errors, setError } = useForm({ instruction: '' });

    function vouch(event: MouseEvent<HTMLButtonElement>) {
        const editor = event.currentTarget.closest<HTMLElement>('[data-routine-editor]');

        // The saved words shown here, and not what's being typed below...
        transform(() => ({ name, instruction, only_when, github, check }));
        post(`/routines/${id}/vouch`, {
            ...inBackground,
            ...ifOffline((reason) => setError('instruction', reason)),
            onSuccess: () => editor?.focus(),
        });
    }

    return (
        <section aria-label="Not checked" className="space-y-3 rounded-xl border p-3 text-body-sm">
            {routine.unchecked && (
                <p className="text-muted-foreground">
                    {routine.by_nano
                        ? 'Nobody checked this. The nano wrote it after reading something from outside, such as a web page, or from someone else.'
                        : 'You haven’t checked this. It came with an import, or from someone else before you took it over.'}{' '}
                    {UNTIL_CHECKED[mode]}
                </p>
            )}
            {routine.on_behalf && (
                <p className="wrap-anywhere text-muted-foreground">
                    {askedFor(routine.on_behalf)} That ends when you rewrite the instruction, or say
                    it looks right.
                </p>
            )}
            <div className="space-y-1 wrap-anywhere">
                <p className="font-medium">{reveal(name)}</p>
                <p className="whitespace-pre-wrap">{reveal(instruction)}</p>
                {check && (
                    <p className="whitespace-pre-wrap">
                        This command looks first whether there’s anything to do:{' '}
                        <code className="font-mono">{reveal(check)}</code>
                    </p>
                )}
                {github.length > 0 && <p>On GitHub, these start it: {listEvents(github)}</p>}
                {only_when.length > 0 && (
                    <p className="whitespace-pre-wrap">
                        Only when an event contains: {reveal(only_when.join(', '))}
                    </p>
                )}
                {only_when.length === 0 && takesEvents(routine) && (
                    <p>Every event starts it, whatever it says.</p>
                )}
            </div>
            <Problem text={errors.instruction} />
            <Button variant="secondary" size="sm" disabled={processing} onClick={vouch}>
                Looks right
            </Button>
        </section>
    );
}
