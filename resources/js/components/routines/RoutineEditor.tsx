// Adapted from Rakazo (https://github.com/elie222/rakazo), Apache-2.0. Changed for Nanocrew.
import { router, usePage } from '@inertiajs/react';
import { useState } from 'react';
import type { FormEvent } from 'react';

import ConfirmButton from '@/components/ConfirmButton';
import Field from '@/components/Field';
import ActiveSwitch from '@/components/routines/ActiveSwitch';
import LeaveButton from '@/components/routines/LeaveButton';
import RunButton from '@/components/routines/RunButton';
import RunHistory from '@/components/routines/RunHistory';
import UncheckedRoutine from '@/components/routines/UncheckedRoutine';
import WebhookCard from '@/components/routines/WebhookCard';
import WhenFields from '@/components/routines/WhenFields';
import SwitchField from '@/components/SwitchField';
import { Button } from '@/components/ui/button';
import { Input } from '@/components/ui/input';
import { Label } from '@/components/ui/label';
import { Textarea } from '@/components/ui/textarea';
import { dropRoutineDraft } from '@/lib/routine-drafts';
import { currentRun, RUN_STATES, summarise } from '@/lib/routines';
import { ifOffline, inBackground } from '@/lib/saves';
import type { ApprovalMode, Nano, Routine } from '@/lib/types';
import { useRoutineForm } from '@/lib/use-routine-form';

interface Props {
    nano: Nano;
    /** Empty for a new one. */
    routine?: Routine;
    onClose: () => void;
}

export default function RoutineEditor({ nano, routine, onClose }: Props) {
    const { form, changed, update } = useRoutineForm(nano.id, routine);
    const [errors, setErrors] = useState<Record<string, string | undefined>>({});
    const [saving, setSaving] = useState(false);
    const isChanged = Object.keys(changed).length > 0;
    const going = routine && currentRun(routine);
    const { accountApprovalMode } = usePage<{ accountApprovalMode: ApprovalMode }>().props;
    const mode = nano.approval_mode ?? accountApprovalMode;

    function leave() {
        dropRoutineDraft(nano.id);
        onClose();
    }

    function save(event: FormEvent) {
        event.preventDefault();

        const visit = {
            ...inBackground,
            onStart: () => {
                setSaving(true);
                setErrors({});
            },
            ...ifOffline((form) => setErrors({ form })),
            onSuccess: leave,
            onError: setErrors,
            onFinish: () => setSaving(false),
        };

        if (routine) {
            router.patch(`/routines/${routine.id}`, { ...changed }, visit);
        } else {
            router.post(`/nanos/${nano.id}/routines`, { ...form }, visit);
        }
    }

    return (
        <div
            // Takes the focus when the button that had it goes away...
            tabIndex={-1}
            data-routine-editor
            className="space-y-6 p-4 outline-none focus-visible:ring-3 focus-visible:ring-ring/50 focus-visible:ring-inset"
        >
            <LeaveButton unsaved={isChanged} onLeave={leave} />
            {routine && (
                <div className="space-y-2">
                    <div className="flex min-h-8 items-center gap-2">
                        <Label className="mr-auto">
                            <ActiveSwitch routine={routine} onError={(run) => setErrors({ run })} />
                            Active
                        </Label>
                        {going && (
                            <span role="status" className="text-label text-muted-foreground">
                                {RUN_STATES[going.status]}
                            </span>
                        )}
                        <RunButton
                            routine={routine}
                            labelled
                            disabled={isChanged || nano.archived_at !== null}
                            onError={(run) => setErrors({ run })}
                        />
                    </div>
                    {routine.gave_up && (
                        <p className="text-body-sm text-warning">{summarise(routine)}</p>
                    )}
                    {errors.run && (
                        <p role="alert" className="text-body-sm text-destructive">
                            {errors.run}
                        </p>
                    )}
                </div>
            )}
            {routine?.unchecked && <UncheckedRoutine routine={routine} mode={mode} />}
            <form onSubmit={save} className="space-y-4">
                <Field label="Name" error={errors.name}>
                    {(control) => (
                        <Input
                            {...control}
                            value={form.name}
                            required
                            maxLength={80}
                            placeholder="Morning summary"
                            onChange={(event) => update({ name: event.target.value })}
                        />
                    )}
                </Field>
                <Field label="Instruction" error={errors.instruction}>
                    {(control) => (
                        <Textarea
                            {...control}
                            value={form.instruction}
                            required
                            rows={4}
                            maxLength={10_000}
                            placeholder={`What should ${nano.name} do each time?`}
                            onChange={(event) => update({ instruction: event.target.value })}
                        />
                    )}
                </Field>
                <WhenFields
                    when={form.when}
                    errors={errors}
                    onChange={(when) => update({ when })}
                />
                <SwitchField
                    label="Send what it says to Telegram"
                    hint="All of it, to the account you linked in Settings, under Messaging."
                    checked={form.to_telegram}
                    onChange={(to_telegram) => update({ to_telegram })}
                />
                {errors.form && (
                    <p role="alert" className="text-body-sm text-destructive">
                        {errors.form}
                    </p>
                )}
                <Button type="submit" disabled={saving || (routine !== undefined && !isChanged)}>
                    {routine ? 'Save' : 'Create routine'}
                </Button>
            </form>
            {routine && (
                <>
                    <WebhookCard routine={routine} archived={nano.archived_at !== null} />
                    <RunHistory routine={routine} mode={mode} />
                    {errors.remove && (
                        <p role="alert" className="text-body-sm text-destructive">
                            {errors.remove}
                        </p>
                    )}
                    <ConfirmButton
                        label="Delete routine"
                        title={`Delete “${routine.name}”?`}
                        action="Delete routine"
                        onConfirm={() =>
                            router.delete(`/routines/${routine.id}`, {
                                ...inBackground,
                                ...ifOffline((remove) => setErrors({ remove })),
                                onStart: () => setErrors({}),
                                onSuccess: leave,
                            })
                        }
                    >
                        It won’t run again. What it said in the chat stays.
                    </ConfirmButton>
                </>
            )}
        </div>
    );
}
