// Adapted from Rakazo (https://github.com/elie222/rakazo), Apache-2.0. Changed for Nanocrew.
import { Link, usePage } from '@inertiajs/react';
import { useState } from 'react';

import Field from '@/components/Field';
import { Input } from '@/components/ui/input';
import {
    Select,
    SelectContent,
    SelectItem,
    SelectTrigger,
    SelectValue,
} from '@/components/ui/select';
import { KINDS, splitMinutes, switchTo, UNITS, WEEKDAYS } from '@/lib/schedules';
import type { SharedProps, When } from '@/lib/types';

interface Props {
    when: When;
    errors: Record<string, string | undefined>;
    onChange: (when: When) => void;
}

/** How often a routine runs, and the rest of what that needs. */
export default function WhenFields({ when, errors, onChange }: Props) {
    const { timezone } = usePage<SharedProps>().props;
    const { kind } = when;
    const change = (part: Partial<When>) => onChange({ ...when, ...part });
    const onTheClock = kind !== 'manual' && kind !== 'interval';

    return (
        <div className="space-y-3">
            <Field label="When to run">
                {(control) => (
                    <Choice
                        control={control}
                        value={kind}
                        options={KINDS}
                        onChange={(next) => onChange(switchTo(next, when))}
                    />
                )}
            </Field>
            {kind === 'weekly' && (
                <Field label="Day" error={errors.weekday}>
                    {(control) => (
                        <Choice
                            control={control}
                            value={when.weekday ?? 1}
                            options={WEEKDAYS}
                            onChange={(weekday) => change({ weekday })}
                        />
                    )}
                </Field>
            )}
            {kind === 'monthly' && (
                <Field
                    label="Day of the month"
                    hint={(when.day ?? 1) > 28 ? 'Or the last day of a shorter month.' : undefined}
                    error={errors.day}
                >
                    {(control) => (
                        <NumberInput
                            {...control}
                            min={1}
                            max={31}
                            value={when.day}
                            onNumber={(day) => change({ day })}
                        />
                    )}
                </Field>
            )}
            {when.time !== null && (
                <Field label="Time" error={errors.time}>
                    {(control) => (
                        <Input
                            {...control}
                            type="time"
                            required
                            value={when.time ?? ''}
                            onChange={(event) => change({ time: event.target.value })}
                        />
                    )}
                </Field>
            )}
            {kind === 'hourly' && (
                <Field label="Minute of the hour" error={errors.minute}>
                    {(control) => (
                        <NumberInput
                            {...control}
                            min={0}
                            max={59}
                            value={when.minute}
                            onNumber={(minute) => change({ minute })}
                        />
                    )}
                </Field>
            )}
            {kind === 'interval' && (
                <Interval
                    minutes={when.minutes}
                    error={errors.minutes}
                    onChange={(minutes) => change({ minutes })}
                />
            )}
            {kind === 'once' && (
                <Field label="Date and time" error={errors.at}>
                    {(control) => (
                        <Input
                            {...control}
                            type="datetime-local"
                            required
                            value={when.at ?? ''}
                            onChange={(event) => change({ at: event.target.value })}
                        />
                    )}
                </Field>
            )}
            {kind === 'cron' && (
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
                            onChange={(event) => change({ cron: event.target.value })}
                        />
                    )}
                </Field>
            )}
            {onTheClock && (
                <p className="text-body-sm text-muted-foreground">
                    Times are in{' '}
                    <Link href="/settings/timezone" className="text-link hover:underline">
                        {(timezone ?? 'UTC').replaceAll('_', ' ')}
                    </Link>
                    .
                </p>
            )}
        </div>
    );
}

interface Control {
    id: string;
    'aria-invalid': boolean;
    'aria-describedby': string | undefined;
}

interface ChoiceProps<Value> {
    control: Control;
    value: Value;
    options: readonly { value: Value; label: string }[];
    onChange: (value: Value) => void;
}

function Choice<Value extends string | number>({
    control,
    value,
    options,
    onChange,
}: ChoiceProps<Value>) {
    return (
        <Select
            items={options}
            value={value}
            onValueChange={(next: Value | null) => next !== null && onChange(next)}
        >
            <SelectTrigger {...control} className="w-full">
                <SelectValue />
            </SelectTrigger>
            <SelectContent>
                {options.map((option) => (
                    <SelectItem key={option.value} value={option.value}>
                        {option.label}
                    </SelectItem>
                ))}
            </SelectContent>
        </Select>
    );
}

type NumberInputProps = Control & {
    min: number;
    max?: number;
    value: number | null;
    onNumber: (value: number | null) => void;
};

function NumberInput({ value, onNumber, ...input }: NumberInputProps) {
    return (
        <Input
            {...input}
            type="number"
            required
            value={value ?? ''}
            onChange={({ target }) => onNumber(target.value === '' ? null : Number(target.value))}
        />
    );
}

interface IntervalProps {
    minutes: number | null;
    error?: string;
    onChange: (minutes: number | null) => void;
}

function Interval({ minutes, error, onChange }: IntervalProps) {
    const [{ amount, unit }, setSpan] = useState<{
        amount: number | null;
        unit: (typeof UNITS)[number]['value'];
    }>(() => splitMinutes(minutes ?? 60));

    function update(next: { amount: number | null; unit: typeof unit }) {
        const size = UNITS.find(({ value }) => value === next.unit)?.minutes ?? 1;

        setSpan(next);
        onChange(next.amount === null ? null : next.amount * size);
    }

    return (
        <div className="grid grid-cols-2 gap-3">
            <Field label="Every" error={error}>
                {(control) => (
                    <NumberInput
                        {...control}
                        min={unit === 'minutes' ? 5 : 1}
                        value={amount}
                        onNumber={(next) => update({ amount: next, unit })}
                    />
                )}
            </Field>
            <Field label="Unit">
                {(control) => (
                    <Choice
                        control={control}
                        value={unit}
                        options={UNITS}
                        onChange={(next) => update({ amount, unit: next })}
                    />
                )}
            </Field>
        </div>
    );
}
