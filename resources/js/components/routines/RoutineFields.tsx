import { router, usePage } from '@inertiajs/react';
import { useState } from 'react';
import type { FormEvent } from 'react';

import Field from '@/components/Field';
import Problem from '@/components/Problem';
import Schedules from '@/components/routines/Schedules';
import SwitchField from '@/components/SwitchField';
import { Button } from '@/components/ui/button';
import { Input } from '@/components/ui/input';
import { Textarea } from '@/components/ui/textarea';
import { takesEvents } from '@/lib/routines';
import { ifOffline, inBackground } from '@/lib/saves';
import type { Nano, Routine } from '@/lib/types';
import type { useRoutineForm } from '@/lib/use-routine-form';

interface Props {
    nano: Nano;
    routine?: Routine;
    draft: ReturnType<typeof useRoutineForm>;
    canSave: boolean;
    onSaved: () => void;
}

/** What a routine does and when, as its owner types it. */
export default function RoutineFields({ nano, routine, draft, canSave, onSaved }: Props) {
    const { form, changed, update } = draft;
    const { hasTelegram } = usePage<{ hasTelegram: boolean }>().props;
    const [errors, setErrors] = useState<Record<string, string | undefined>>({});
    const [isSaving, setIsSaving] = useState(false);

    function save(event: FormEvent) {
        event.preventDefault();

        const visit = {
            ...inBackground,
            ...ifOffline((reason) => setErrors({ form: reason })),
            onStart: () => {
                setErrors({});
                setIsSaving(true);
            },
            onSuccess: onSaved,
            onError: setErrors,
            onFinish: () => setIsSaving(false),
        };

        if (routine) {
            router.patch(`/routines/${routine.id}`, { ...changed }, visit);
        } else {
            router.post(`/nanos/${nano.id}/routines`, { ...form }, visit);
        }
    }

    const name = (
        <Field label={routine ? 'Name' : 'Name (optional)'} error={errors.name}>
            {(control) => (
                <Input
                    {...control}
                    required={routine !== undefined}
                    maxLength={80}
                    placeholder="Morning summary"
                    value={form.name}
                    onChange={({ target }) => update({ name: target.value })}
                />
            )}
        </Field>
    );

    return (
        <form autoComplete="off" onSubmit={save} className="space-y-4">
            {routine && name}
            <Field label="Instruction" error={errors.instruction}>
                {(control) => (
                    <Textarea
                        {...control}
                        required
                        rows={4}
                        maxLength={10_000}
                        placeholder={`What should ${nano.name} do each time?`}
                        value={form.instruction}
                        onChange={({ target }) => update({ instruction: target.value })}
                    />
                )}
            </Field>
            <Schedules when={form.when} errors={errors} onChange={(when) => update({ when })} />
            {!routine && name}
            {(takesEvents(routine) || form.only_when.length > 0) && (
                <Field
                    label="Only when an event contains"
                    hint="One word or phrase per line, and one of them is enough. Leave it empty to start for every event."
                    error={errors.only_when}
                >
                    {(control) => (
                        <Textarea
                            {...control}
                            rows={2}
                            placeholder="urgent"
                            value={form.only_when.join('\n')}
                            onChange={({ target }) =>
                                update({
                                    only_when: target.value === '' ? [] : target.value.split('\n'),
                                })
                            }
                        />
                    )}
                </Field>
            )}
            {(routine?.wait_until || form.wait_until) && (
                <Field
                    label="Wait until"
                    hint={`${nano.name} tells you if it hasn’t happened by then. Empty this to let the routine go on for good.`}
                    error={errors.wait_until}
                >
                    {(control) => (
                        <Input
                            {...control}
                            type="datetime-local"
                            value={form.wait_until}
                            onChange={({ target }) => update({ wait_until: target.value })}
                        />
                    )}
                </Field>
            )}
            <Field
                label="Check first"
                hint={`Optional. A command on ${nano.name}’s computer that prints what’s new. If it prints nothing, the run is skipped and costs nothing.`}
                error={errors.check}
            >
                {(control) => (
                    <Textarea
                        {...control}
                        rows={2}
                        maxLength={10_000}
                        spellCheck={false}
                        autoCapitalize="off"
                        className="font-mono"
                        value={form.check}
                        onChange={({ target }) => update({ check: target.value })}
                    />
                )}
            </Field>
            {(hasTelegram || form.to_telegram) && (
                <SwitchField
                    label="Send what it says to Telegram"
                    hint="All of it, to the account you linked in Settings, under Messaging."
                    checked={form.to_telegram}
                    onChange={(to_telegram) => update({ to_telegram })}
                />
            )}
            <Problem text={errors.form} />
            <Button type="submit" disabled={isSaving || !canSave}>
                {routine ? 'Save' : 'Create routine'}
            </Button>
        </form>
    );
}
