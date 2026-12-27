import { Head, router, useForm } from '@inertiajs/react';
import { useState } from 'react';
import type { FormEvent } from 'react';

import Intro from '@/components/settings/Intro';
import Setting from '@/components/settings/Setting';
import CarrierFields from '@/components/CarrierFields';
import CallNano from '@/components/CallNano';
import type { Phone } from '@/components/CallNano';
import Choice from '@/components/Choice';
import ConfirmButton from '@/components/ConfirmButton';
import Field from '@/components/Field';
import SwitchField from '@/components/SwitchField';
import { Button } from '@/components/ui/button';
import { Input } from '@/components/ui/input';
import { CARRIERS, keepsToken } from '@/lib/carriers';
import type { Carrier } from '@/lib/carriers';
import { ifOffline } from '@/lib/saves';

interface CallSetting {
    carrier: Carrier;
    account: string;
    /** Only Telnyx has one. */
    public_key: string | null;
    number: string;
    allowed: string;
    refused: string;
    model: string;
    most_minutes: number;
    most_a_day: number;
    shared: boolean;
    /** Whether people can call their nanos on the number. */
    answers: boolean;
}

interface Props {
    /** Whether the nanos of whoever is looking can call people. */
    is_on: boolean;
    /** The number to call a nano on, if that's possible. */
    answers_on: string | null;
    /** The phone they call from, if they said so. */
    phone: Phone | null;
    /** Only for whoever can change it. */
    current: CallSetting | null;
    models: { id: string; name: string }[];
    /** The phone company it goes through. */
    carried_by: string | null;
    /** Whether a phone company can reach this server. */
    can_be_reached: boolean;
    manages: boolean;
}

export default function Calls({
    manages,
    is_on: isOn,
    can_be_reached: isReachable,
    answers_on: number,
    carried_by: company,
    phone,
    ...rest
}: Props) {
    return (
        <>
            <Head title="Calls" />
            <Intro>
                A nano can phone someone for you, such as a restaurant or a hotline. It asks you
                before every call and says that it’s an AI. You read along, answer its questions and
                can hang up. It takes a number at a phone company and a voice model from OpenRouter,
                and you pay both by the minute.
            </Intro>
            {number && <CallNano number={number} company={company} phone={phone} />}
            {!manages && (
                <p className="text-body">
                    {isOn ? 'Your nanos can call people.' : 'Calls are off for your nanos.'} Whoever
                    installed Nanocrew can change this.
                </p>
            )}
            {manages && !isReachable && (
                <p className="mb-8 rounded-xl border px-4 py-3 text-body">
                    No phone company can reach this server yet. Its address, APP_URL, has to begin
                    with https:// and work from the internet.
                </p>
            )}
            {manages && <CallForm {...rest} />}
        </>
    );
}

const NEW: CallSetting = {
    carrier: 'twilio',
    account: '',
    public_key: null,
    number: '',
    allowed: '',
    refused: '',
    model: '',
    most_minutes: 15,
    most_a_day: 10,
    shared: false,
    answers: false,
};

function CallForm({ current, models }: Pick<Props, 'current' | 'models'>) {
    const [offline, setOffline] = useState<string>();
    const {
        data,
        setData,
        transform,
        put,
        reset,
        processing,
        errors,
        isDirty,
        recentlySuccessful,
    } = useForm({
        ...NEW,
        model: models[0]?.id ?? '',
        ...current,
        public_key: current?.public_key ?? '',
        token: '',
    });

    function save(event: FormEvent) {
        event.preventDefault();
        setOffline(undefined);
        transform((form) => ({
            ...form,
            token: form.token || null,
            refused: form.refused || null,
        }));
        put('/settings/calls', {
            preserveScroll: true,
            ...ifOffline(setOffline),
            onSuccess: () => reset('token'),
        });
    }

    return (
        <form onSubmit={save}>
            <Setting id="account" title="Your number" className="space-y-4">
                <CarrierFields
                    values={data}
                    errors={errors}
                    use="calls"
                    saved={keepsToken(data, current)}
                    needsToken={!keepsToken(data, current)}
                    onChange={(changed) => setData({ ...data, ...changed })}
                />
            </Setting>
            <Setting id="limits" title="Voice and limits" className="space-y-4">
                <Field label="Voice" error={errors.model}>
                    {(control) => (
                        <Choice
                            {...control}
                            value={data.model}
                            options={models.map(({ id, name }) => ({ value: id, label: name }))}
                            onChange={(model) => setData('model', model)}
                        />
                    )}
                </Field>
                <LimitFields
                    values={data}
                    errors={errors}
                    onChange={(changed) => setData({ ...data, ...changed })}
                />
            </Setting>
            <div className="flex items-center gap-3 border-t pt-8">
                <Button type="submit" disabled={processing}>
                    {current ? 'Save' : 'Turn on'}
                </Button>
                {current && (
                    <ConfirmButton
                        label="Turn off"
                        title="Turn calls off?"
                        action="Turn off"
                        variant="outline"
                        onConfirm={() =>
                            router.delete('/settings/calls', {
                                preserveScroll: true,
                                ...ifOffline(setOffline),
                            })
                        }
                    >
                        Calls that are going on end now, and Nanocrew forgets the token.
                    </ConfirmButton>
                )}
                <p role="status" className="text-body-sm text-muted-foreground">
                    {offline ?? (recentlySuccessful && !isDirty ? 'Saved' : '')}
                </p>
            </div>
        </form>
    );
}

type Values = Omit<CallSetting, 'public_key'> & { public_key: string; token: string };

interface FieldsProps {
    values: Values;
    errors: Partial<Record<keyof Values, string>>;
    onChange: (changed: Partial<Values>) => void;
}

function LimitFields({ values, errors, onChange }: FieldsProps) {
    return (
        <>
            <Field
                label="Numbers they may call"
                hint="How those begin, with spaces between: +49 is all of Germany. No others are called."
                error={errors.allowed}
            >
                {(control) => (
                    <Input
                        {...control}
                        value={values.allowed}
                        placeholder="+49 +43"
                        autoComplete="off"
                        spellCheck={false}
                        maxLength={1000}
                        required
                        onChange={(event) => onChange({ allowed: event.target.value })}
                    />
                )}
            </Field>
            <Field
                label="Except (optional)"
                hint="Beginnings that are never called, such as the expensive ones of your country."
                error={errors.refused}
            >
                {(control) => (
                    <Input
                        {...control}
                        value={values.refused}
                        placeholder="+49900 +49137"
                        autoComplete="off"
                        spellCheck={false}
                        maxLength={1000}
                        onChange={(event) => onChange({ refused: event.target.value })}
                    />
                )}
            </Field>
            <div className="grid gap-4 sm:grid-cols-2">
                <NumberField
                    label="Most minutes in a call"
                    value={values.most_minutes}
                    error={errors.most_minutes}
                    min={2}
                    max={60}
                    onChange={(minutes) => onChange({ most_minutes: minutes })}
                />
                <NumberField
                    label="Most calls a day, per person"
                    value={values.most_a_day}
                    error={errors.most_a_day}
                    min={1}
                    max={200}
                    onChange={(calls) => onChange({ most_a_day: calls })}
                />
            </div>
            <SwitchField
                label="Other people’s nanos may call too, from your number"
                hint="You pay for the line. The voice is paid by whoever’s nano calls. While this is off, only yours can."
                checked={values.shared}
                onChange={(shared) => onChange({ shared })}
            />
            <SwitchField
                label="People can call their nanos on this number"
                hint={`Nanocrew then tells ${CARRIERS[values.carrier].name} to send its calls here, in place of what’s set up there. Everyone needs a code of their own, and you pay for the minutes.`}
                checked={values.answers}
                onChange={(answers) => onChange({ answers })}
            />
            {errors.answers && (
                <p role="alert" className="text-body-sm text-destructive">
                    {errors.answers}
                </p>
            )}
        </>
    );
}

interface NumberProps {
    label: string;
    value: number;
    error?: string;
    min: number;
    max: number;
    onChange: (value: number) => void;
}

function NumberField({ label, value, error, min, max, onChange }: NumberProps) {
    return (
        <Field label={label} error={error}>
            {(control) => (
                <Input
                    {...control}
                    type="number"
                    // Empty while someone types another one...
                    value={Number.isNaN(value) ? '' : value}
                    min={min}
                    max={max}
                    required
                    onChange={(event) => onChange(event.target.valueAsNumber)}
                />
            )}
        </Field>
    );
}
