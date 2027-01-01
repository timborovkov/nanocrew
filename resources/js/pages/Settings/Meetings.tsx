import { Head, router, useForm } from '@inertiajs/react';
import { useState } from 'react';
import type { FormEvent } from 'react';

import Setting from '@/components/settings/Setting';
import Intro from '@/components/settings/Intro';
import Choice from '@/components/Choice';
import { SecretField } from '@/components/connections/SecretFields';
import Field from '@/components/Field';
import SwitchField from '@/components/SwitchField';
import { Button } from '@/components/ui/button';
import { Input } from '@/components/ui/input';
import { SERVICES } from '@/lib/meetings';
import type { MeetingService } from '@/lib/meetings';
import { ifOffline } from '@/lib/saves';

interface Props {
    /** Null while it's off, or not for whoever is looking. */
    service: MeetingService | null;
    /** Only for whoever can change it. */
    address: string | null;
    shared: boolean;
    manages: boolean;
}

export default function Meetings({ manages, ...current }: Props) {
    return (
        <>
            <Head title="Meetings" />
            <Intro>
                Give a nano the link to a Zoom, Google Meet or Microsoft Teams meeting, and it
                joins, listens and writes it up for you. Everyone there sees it. Ask them before you
                bring one, because in many places you have to.
            </Intro>
            <Setting id="service" title="Service" about="What joins the meeting for a nano.">
                {manages ? (
                    <MeetingForm {...current} />
                ) : (
                    <>
                        <About service={current.service ?? 'off'} />
                        <p className="mt-4 text-body">
                            Whoever installed Nanocrew can change this.
                        </p>
                    </>
                )}
            </Setting>
        </>
    );
}

function MeetingForm({ service, address, shared }: Omit<Props, 'manages'>) {
    const [offline, setOffline] = useState<string>();
    const [isTurningOff, setTurningOff] = useState(false);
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
        service: service ?? ('off' as const),
        address: address ?? '',
        key: '',
        shared,
    });
    const keepsKey =
        service !== null &&
        data.service === service &&
        (service !== 'own_vexa' || data.address === address);

    function save(event: FormEvent) {
        event.preventDefault();
        setOffline(undefined);

        if (data.service === 'off') {
            setTurningOff(true);
            router.delete('/settings/meetings', {
                preserveScroll: true,
                ...ifOffline(setOffline),
                onFinish: () => setTurningOff(false),
            });

            return;
        }

        transform((form) => ({ ...form, address: form.address || null, key: form.key || null }));
        put('/settings/meetings', {
            preserveScroll: true,
            ...ifOffline(setOffline),
            onSuccess: () => reset('key'),
        });
    }

    return (
        <form onSubmit={save} className="space-y-4">
            <Field label="Join with" error={errors.service ?? offline}>
                {(control) => (
                    <Choice
                        {...control}
                        value={data.service}
                        options={SERVICES.map(({ id, label }) => ({ value: id, label }))}
                        onChange={(next) =>
                            // A key and a yes are about one service...
                            setData({
                                ...data,
                                service: next,
                                key: '',
                                shared: next === service && shared,
                            })
                        }
                    />
                )}
            </Field>
            <p className="text-body text-muted-foreground">{aboutOf(data.service).about}</p>
            {data.service !== 'off' && (
                <ServiceFields
                    service={data.service}
                    values={data}
                    errors={errors}
                    keepsKey={keepsKey}
                    onChange={(changed) => setData({ ...data, ...changed })}
                />
            )}
            <div className="flex items-center gap-3">
                <Button type="submit" disabled={processing || isTurningOff}>
                    Save
                </Button>
                <p role="status" className="text-body-sm text-muted-foreground">
                    {recentlySuccessful && !isDirty ? 'Saved' : ''}
                </p>
            </div>
            {service && data.service !== service && (
                <p className="text-body-sm text-muted-foreground">
                    Nanos that are in a meeting right now leave it when you save this.
                </p>
            )}
        </form>
    );
}

/** For whoever can’t change it. */
function About({ service }: { service: MeetingService | 'off' }) {
    const { label, about } = aboutOf(service);

    return (
        <div className="rounded-xl border px-4 py-3 text-body">
            <p className="font-medium">{label}</p>
            <p className="mt-1 text-muted-foreground">{about}</p>
        </div>
    );
}

function aboutOf(service: MeetingService | 'off') {
    return SERVICES.find(({ id }) => id === service) ?? SERVICES[0];
}

interface Values {
    address: string;
    key: string;
    shared: boolean;
}

interface ServiceFieldsProps {
    service: MeetingService;
    values: Values;
    errors: Partial<Record<keyof Values, string>>;
    /** Whether the key that's saved is one for what's chosen. */
    keepsKey: boolean;
    onChange: (changed: Partial<Values>) => void;
}

function ServiceFields({ service, values, errors, keepsKey, onChange }: ServiceFieldsProps) {
    const isOwn = service === 'own_vexa';
    const keyHint = SERVICES.find(({ id }) => id === service)?.keyHint ?? '';

    return (
        <>
            {isOwn && (
                <Field
                    label="Address"
                    hint="Where its API is, such as http://192.168.1.20:18056."
                    error={errors.address}
                >
                    {(control) => (
                        <Input
                            {...control}
                            value={values.address}
                            autoComplete="off"
                            spellCheck={false}
                            inputMode="url"
                            maxLength={2000}
                            required
                            onChange={(event) => onChange({ address: event.target.value })}
                        />
                    )}
                </Field>
            )}
            <SecretField
                label="API key"
                hint={keyHint}
                saved={keepsKey}
                value={values.key}
                error={errors.key}
                required={!keepsKey}
                onChange={(key) => onChange({ key })}
            />
            <SwitchField
                label={
                    isOwn
                        ? 'Other people’s nanos may use this too'
                        : 'Other people’s nanos may use this too, at your cost'
                }
                hint="While this is off, their nanos can’t join meetings."
                checked={values.shared}
                onChange={(shared) => onChange({ shared })}
            />
        </>
    );
}
