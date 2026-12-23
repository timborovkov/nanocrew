import { Link, usePage } from '@inertiajs/react';
import { useState } from 'react';
import type { ComponentProps } from 'react';

import Choice from '@/components/Choice';
import Field from '@/components/Field';
import { Input } from '@/components/ui/input';
import { inMinutes, KINDS, splitMinutes, switchTo, UNITS, WEEKDAYS } from '@/lib/schedules';
import type { Unit } from '@/lib/schedules';
import type { SharedProps, When } from '@/lib/types';

interface Props {
    when: When;
    errors: Record<string, string | undefined>;
    onChange: (when: When) => void;
}

/** How often a routine runs, and then only what that still needs to know. */
export default function WhenFields({ when, errors, onChange }: Props) {
    const usesClock = !['manual', 'interval'].includes(when.kind);

    return (
        <div className="space-y-4">
            <Field label="When to run">
                {(control) => (
                    <Choice
                        {...control}
                        value={when.kind}
                        options={KINDS}
                        onChange={(kind) => onChange(switchTo(kind, when))}
                    />
                )}
            </Field>
            <Moment when={when} errors={errors} change={(part) => onChange({ ...when, ...part })} />
            {usesClock && <ClockNote />}
        </div>
    );
}

interface MomentProps {
    when: When;
    errors: Props['errors'];
    change: (part: Partial<When>) => void;
}

function Moment({ when, errors, change }: MomentProps) {
    const time = <TimeField value={when.time} error={errors.time} change={change} />;

    switch (when.kind) {
        case 'manual':
            return null;
        case 'daily':
        case 'weekdays':
            return time;
        case 'hourly':
            return (
                <Field label="Minute of the hour" error={errors.minute}>
                    {(control) => (
                        <NumberInput
                            {...control}
                            min={0}
                            max={59}
                            number={when.minute}
                            onNumber={(minute) => change({ minute })}
                        />
                    )}
                </Field>
            );
        case 'weekly':
            return (
                <Pair>
                    <Field label="Day" error={errors.weekday}>
                        {(control) => (
                            <Choice
                                {...control}
                                value={when.weekday ?? 1}
                                options={WEEKDAYS}
                                onChange={(weekday) => change({ weekday })}
                            />
                        )}
                    </Field>
                    {time}
                </Pair>
            );
        case 'monthly':
            return (
                <Pair>
                    <Field
                        label="Day of the month"
                        hint={
                            (when.day ?? 1) > 28 ? 'Or the last day of a shorter month.' : undefined
                        }
                        error={errors.day}
                    >
                        {(control) => (
                            <NumberInput
                                {...control}
                                min={1}
                                max={31}
                                number={when.day}
                                onNumber={(day) => change({ day })}
                            />
                        )}
                    </Field>
                    {time}
                </Pair>
            );
        case 'interval':
            return (
                <Interval
                    minutes={when.minutes}
                    error={errors.minutes}
                    onChange={(minutes) => change({ minutes })}
                />
            );
        case 'once':
            return (
                <Field label="Date and time" error={errors.at}>
                    {(control) => (
                        <Input
                            {...control}
                            required
                            type="datetime-local"
                            value={when.at ?? ''}
                            onChange={({ target }) => change({ at: target.value })}
                        />
                    )}
                </Field>
            );
        case 'cron':
            return (
                <Field
                    label="Cron expression"
                    hint="Minute, hour, day of the month, month, day of the week."
                    error={errors.cron}
                >
                    {(control) => (
                        <Input
                            {...control}
                            required
                            maxLength={200}
                            spellCheck={false}
                            className="font-mono"
                            value={when.cron ?? ''}
                            onChange={({ target }) => change({ cron: target.value })}
                        />
                    )}
                </Field>
            );
    }
}

function TimeField({ value, error, change }: TimeFieldProps) {
    return (
        <Field label="Time" error={error}>
            {(control) => (
                <Input
                    {...control}
                    required
                    type="time"
                    value={value ?? ''}
                    onChange={({ target }) => change({ time: target.value })}
                />
            )}
        </Field>
    );
}

interface TimeFieldProps extends Pick<MomentProps, 'change'> {
    value: string | null;
    error?: string;
}

/** Two short fields next to each other. */
function Pair(props: ComponentProps<'div'>) {
    return <div className="grid grid-cols-2 items-start gap-3" {...props} />;
}

function ClockNote() {
    const { timezone } = usePage<SharedProps>().props;

    return (
        <p className="text-body-sm text-muted-foreground">
            Times are in{' '}
            <Link href="/settings/timezone" className="text-link hover:underline">
                {(timezone ?? 'UTC').replaceAll('_', ' ')}
            </Link>
            .
        </p>
    );
}

interface NumberInputProps extends Omit<
    ComponentProps<typeof Input>,
    'type' | 'value' | 'onChange'
> {
    /** Empty while there's nothing in the field. */
    number: number | null;
    onNumber: (number: number | null) => void;
}

function NumberInput({ number, onNumber, ...input }: NumberInputProps) {
    return (
        <Input
            {...input}
            required
            type="number"
            value={number ?? ''}
            onChange={({ target }) => onNumber(target.value ? Number(target.value) : null)}
        />
    );
}

interface IntervalProps {
    minutes: number | null;
    error?: string;
    onChange: (minutes: number | null) => void;
}

/** Keeps the unit someone chose, so 120 minutes don't turn into 2 hours while they type. */
function Interval({ minutes, error, onChange }: IntervalProps) {
    const [every, setEvery] = useState<{ amount: number | null; unit: Unit }>(() =>
        splitMinutes(minutes ?? 60),
    );

    function update(part: Partial<typeof every>) {
        const next = { ...every, ...part };

        setEvery(next);
        onChange(next.amount === null ? null : inMinutes(next.amount, next.unit));
    }

    return (
        <Pair>
            <Field label="Every" error={error}>
                {(control) => (
                    <NumberInput
                        {...control}
                        min={every.unit === 'minutes' ? 5 : 1}
                        number={every.amount}
                        onNumber={(amount) => update({ amount })}
                    />
                )}
            </Field>
            <Field label="Unit">
                {(control) => (
                    <Choice
                        {...control}
                        value={every.unit}
                        options={UNITS}
                        onChange={(unit) => update({ unit })}
                    />
                )}
            </Field>
        </Pair>
    );
}
