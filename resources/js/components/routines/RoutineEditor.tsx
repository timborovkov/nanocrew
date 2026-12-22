// Adapted from Rakazo (https://github.com/elie222/rakazo), Apache-2.0. Changed for Nanocrew.
import { router } from '@inertiajs/react';
import { useState } from 'react';
import type { FormEvent } from 'react';

import ConfirmButton from '@/components/ConfirmButton';
import Field from '@/components/Field';
import ActiveSwitch from '@/components/routines/ActiveSwitch';
import LeaveButton from '@/components/routines/LeaveButton';
import RunButton from '@/components/routines/RunButton';
import RunHistory from '@/components/routines/RunHistory';
import WebhookCard from '@/components/routines/WebhookCard';
import WhenFields from '@/components/routines/WhenFields';
import { Button } from '@/components/ui/button';
import { Input } from '@/components/ui/input';
import { Label } from '@/components/ui/label';
import { Textarea } from '@/components/ui/textarea';
import { changes, currentRun, RUN_STATES, summarise } from '@/lib/routines';
import type { RoutineForm } from '@/lib/routines';
import { ifOffline, inBackground } from '@/lib/saves';
import { NEW_WHEN } from '@/lib/schedules';
import type { Nano, Routine } from '@/lib/types';

interface Props {
    nano: Nano;
    /** Empty for a new one. */
    routine?: Routine;
    onClose: () => void;
}

export default function RoutineEditor({ nano, routine, onClose }: Props) {
    // What it said when they started. Only what they change from there is sent...
    const [before] = useState<RoutineForm>(() => ({
        name: routine?.name ?? '',
        instruction: routine?.instruction ?? '',
        when: routine?.when ?? NEW_WHEN,
    }));
    const [form, setForm] = useState(before);
    const [errors, setErrors] = useState<Record<string, string | undefined>>({});
    const [saving, setSaving] = useState(false);
    const changed = changes(before, form);
    const isChanged = Object.keys(changed).length > 0;
    const going = routine && currentRun(routine);
    const update = (part: Partial<RoutineForm>) => setForm((now) => ({ ...now, ...part }));

    function save(event: FormEvent) {
        event.preventDefault();

        const visit = {
            ...inBackground,
            onStart: () => {
                setSaving(true);
                setErrors({});
            },
            ...ifOffline((form) => setErrors({ form })),
            onSuccess: onClose,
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
        <div className="space-y-6 p-4">
            <LeaveButton unsaved={isChanged} onLeave={onClose} />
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
                    <RunHistory runs={routine.runs} />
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
                                onSuccess: onClose,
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
