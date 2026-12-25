import { Link, useForm } from '@inertiajs/react';
import { useId } from 'react';
import type { FormEvent } from 'react';

import Field from '@/components/Field';
import Problem from '@/components/Problem';
import SwitchField from '@/components/SwitchField';
import { Button } from '@/components/ui/button';
import { Checkbox } from '@/components/ui/checkbox';
import { Input } from '@/components/ui/input';
import { Label } from '@/components/ui/label';
import { roomText } from '@/lib/backups';
import { WEEKDAYS } from '@/lib/schedules';
import { dateAndTime } from '@/lib/time';
import type { BackupsCard } from '@/lib/types';

const MAX_KEEP = 365;

interface Props {
    backups: BackupsCard;
    timezone: string | null;
}

/** When backups are made by themselves, and how many stay. */
export default function ScheduleForm({ backups, timezone }: Props) {
    const { enabled, days, time, keep, next_run_at } = backups.schedule;
    const form = useForm({ enabled, days, time, keep: String(keep) });
    const { data, errors, processing, isDirty } = form;
    const now = next_run_at
        ? `The next one is ${dateAndTime(next_run_at, timezone)}.`
        : 'Off. Nothing is backed up until you do it.';
    const room = roomText(Number(data.keep), backups);

    function submit(event: FormEvent) {
        event.preventDefault();
        form.transform((input) => ({ ...input, keep: Number(input.keep) }));
        form.put('/settings/backups', { preserveScroll: true, preserveState: true });
    }

    return (
        <section aria-labelledby="schedule">
            <h2 id="schedule" className="mb-3 text-heading3 font-medium">
                Automatic backups
            </h2>
            <form onSubmit={submit} className="space-y-4">
                <SwitchField
                    label="Back up by itself"
                    hint={data.enabled === enabled ? now : 'This only counts once you save it.'}
                    error={errors.enabled}
                    checked={data.enabled}
                    onChange={(checked) => form.setData('enabled', checked)}
                />
                {data.enabled && (
                    <>
                        <Days
                            days={data.days}
                            error={errors.days}
                            onChange={(chosen) => form.setData('days', chosen)}
                        />
                        <div className="grid gap-4 sm:grid-cols-2">
                            <Field
                                label="Time"
                                hint={`In ${timezone ?? 'UTC'}`}
                                error={errors.time}
                            >
                                {(control) => (
                                    <Input
                                        {...control}
                                        type="time"
                                        value={data.time}
                                        required
                                        onChange={(event) =>
                                            form.setData('time', event.target.value)
                                        }
                                    />
                                )}
                            </Field>
                            <Field
                                label="How many to keep"
                                hint="Older automatic ones are deleted after a new one worked. Those you made stay. So do, for each nano, the newest with its files and those from right before its latest and its first loss."
                                error={errors.keep}
                            >
                                {(control) => (
                                    <Input
                                        {...control}
                                        type="number"
                                        min={1}
                                        max={MAX_KEEP}
                                        value={data.keep}
                                        required
                                        onChange={(event) =>
                                            form.setData('keep', event.target.value)
                                        }
                                    />
                                )}
                            </Field>
                        </div>
                        {room && <p className="text-body-sm text-muted-foreground">{room}</p>}
                        <p className="text-body-sm text-muted-foreground">
                            If one fails, you hear it once in{' '}
                            <Link
                                href="/settings/general#notifications"
                                className="text-link hover:underline"
                            >
                                notifications
                            </Link>{' '}
                            and Telegram, where you have them on.
                        </p>
                    </>
                )}
                <Button
                    type="submit"
                    disabled={processing || !isDirty}
                    focusableWhenDisabled
                    className="data-disabled:opacity-50"
                >
                    Save
                </Button>
            </form>
        </section>
    );
}

interface DaysProps {
    days: number[];
    error?: string;
    onChange: (days: number[]) => void;
}

function Days({ days, error, onChange }: DaysProps) {
    const id = useId();

    return (
        <fieldset aria-describedby={error ? `${id}-error` : undefined}>
            <legend className="mb-2 text-body font-medium">Days</legend>
            <div className="flex flex-wrap gap-x-4 gap-y-3">
                {WEEKDAYS.map(({ value, label }) => (
                    <div key={value} className="flex items-center gap-2">
                        <Checkbox
                            id={`${id}-${value}`}
                            checked={days.includes(value)}
                            onCheckedChange={(checked) =>
                                onChange(
                                    checked
                                        ? [...days, value].toSorted((one, other) => one - other)
                                        : days.filter((day) => day !== value),
                                )
                            }
                        />
                        <Label htmlFor={`${id}-${value}`}>{label}</Label>
                    </div>
                ))}
            </div>
            <span id={`${id}-error`}>
                <Problem text={error} className="mt-2" />
            </span>
        </fieldset>
    );
}
