import { Head, router, useForm } from '@inertiajs/react';
import { useState } from 'react';
import type { FormEvent } from 'react';

import Setting from '@/components/settings/Setting';
import Intro from '@/components/settings/Intro';
import Choice from '@/components/Choice';
import ConfirmButton from '@/components/ConfirmButton';
import { SecretField } from '@/components/connections/SecretFields';
import Field from '@/components/Field';
import SwitchField from '@/components/SwitchField';
import { Button } from '@/components/ui/button';
import { Input } from '@/components/ui/input';
import { ifOffline } from '@/lib/saves';
import { SERVICES } from '@/lib/search';
import type { SearchService } from '@/lib/search';

interface Props {
    service: SearchService;
    /** Whether this Nanocrew comes with a search of its own, as its image does. */
    hasBuiltIn: boolean;
    /** Only for whoever can change it. */
    address: string | null;
    /** Whether the service has one. It never comes back here. */
    hasKey: boolean;
    /** Whether the others on this install may use what costs money too. */
    shared: boolean;
    /** How many searches and pages cost money in the last 30 days. */
    paidLookups: number | null;
    manages: boolean;
}

export default function Search({ manages, ...current }: Props) {
    return (
        <>
            <Head title="Web search" />
            <Intro>
                Nanos can search the web and read pages without starting their computer. If it has
                no internet access, they can’t read pages on Never ask, because nobody would see
                where they go.
            </Intro>
            <Setting
                id="service"
                title="Service"
                about={
                    manages
                        ? 'You choose where searches on this install go.'
                        : 'This is where your nanos’ searches go.'
                }
            >
                {manages ? (
                    <SearchForm {...current} />
                ) : (
                    <>
                        <About service={current.service} />
                        <p className="mt-4 text-body">
                            Whoever installed Nanocrew can change this.
                        </p>
                    </>
                )}
            </Setting>
        </>
    );
}

function SearchForm({
    service,
    hasBuiltIn,
    address,
    hasKey,
    shared,
    paidLookups,
}: Omit<Props, 'manages'>) {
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
    } = useForm({ service, address: address ?? '', key: '', shared });
    const keepsKey = hasKey && data.service === service;
    const options = SERVICES.filter(
        ({ id }) => id !== 'built_in' || hasBuiltIn || service === id,
    ).map(({ id, label }) => ({ value: id, label }));
    const chosen = SERVICES.find(({ id }) => id === data.service);

    function save(event: FormEvent) {
        event.preventDefault();
        setOffline(undefined);
        transform((form) => ({ ...form, address: form.address || null, key: form.key || null }));
        put('/settings/search', {
            preserveScroll: true,
            ...ifOffline(setOffline),
            onSuccess: () => reset('key'),
        });
    }

    return (
        <form onSubmit={save} className="space-y-4">
            <Field label="Search with" error={errors.service ?? offline}>
                {(control) => (
                    <Choice
                        {...control}
                        value={data.service}
                        options={options}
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
            {chosen?.wants === 'address' && (
                <Field
                    label="Address"
                    hint="With the one that comes with Nanocrew’s compose.yaml, it’s http://searxng:8080."
                    error={errors.address}
                >
                    {(control) => (
                        <Input
                            {...control}
                            value={data.address}
                            autoComplete="off"
                            spellCheck={false}
                            inputMode="url"
                            maxLength={2000}
                            required
                            onChange={(event) => setData('address', event.target.value)}
                        />
                    )}
                </Field>
            )}
            {chosen?.wants === 'key' && (
                <KeyFields
                    keepsKey={keepsKey}
                    hasBuiltIn={hasBuiltIn}
                    optional={chosen.optional}
                    value={data.key}
                    error={errors.key}
                    shared={data.shared}
                    paidLookups={paidLookups}
                    onChange={(key) => setData('key', key)}
                    onShare={(next) => setData('shared', next)}
                />
            )}
            <div className="flex items-center gap-3">
                <Button type="submit" disabled={processing}>
                    Save
                </Button>
                <p role="status" className="text-body-sm text-muted-foreground">
                    {recentlySuccessful && !isDirty ? 'Saved' : ''}
                </p>
                {keepsKey && chosen && (
                    <RemoveKey
                        label={chosen.label}
                        worksWithout={chosen.optional}
                        disabled={processing}
                        onOffline={setOffline}
                        // The next key may be someone else's to share...
                        onRemoved={() => setData((form) => ({ ...form, key: '', shared: false }))}
                    />
                )}
            </div>
        </form>
    );
}

interface KeyFieldsProps {
    /** Whether the service has one already. */
    keepsKey: boolean;
    hasBuiltIn: boolean;
    optional?: boolean;
    value: string;
    error?: string;
    shared: boolean;
    paidLookups: number | null;
    onChange: (key: string) => void;
    onShare: (shared: boolean) => void;
}

function KeyFields({
    keepsKey,
    hasBuiltIn,
    optional,
    value,
    error,
    shared,
    paidLookups,
    onChange,
    onShare,
}: KeyFieldsProps) {
    return (
        <>
            <SecretField
                label={optional && !keepsKey ? 'API key (optional)' : 'API key'}
                hint="You can’t see it again."
                saved={keepsKey}
                value={value}
                error={error}
                required={!keepsKey && !optional}
                onChange={onChange}
            />
            {/* Without a key it's free, so there's nothing to share... */}
            {(keepsKey || value !== '') && (
                <SwitchField
                    label="Other people’s nanos may use this too, at your cost"
                    hint={
                        hasBuiltIn
                            ? 'While this is off, their nanos use the built-in search.'
                            : 'While this is off, their nanos can’t search the web.'
                    }
                    checked={shared}
                    onChange={onShare}
                />
            )}
            <p className="text-body-sm text-muted-foreground">
                Each request gets up to 10 paid searches and pages, together with everything it
                leads to, such as work for other nanos. {paidNote(paidLookups)}
            </p>
        </>
    );
}

interface RemoveKeyProps {
    /** The service it's for, which stays the one that's chosen. */
    label: string;
    worksWithout?: boolean;
    disabled: boolean;
    onOffline: (reason?: string) => void;
    onRemoved: () => void;
}

function RemoveKey({ label, worksWithout, disabled, onOffline, onRemoved }: RemoveKeyProps) {
    function remove() {
        onOffline(undefined);
        router.delete('/settings/search/key', {
            preserveScroll: true,
            ...ifOffline(onOffline),
            onSuccess: onRemoved,
        });
    }

    return (
        <ConfirmButton
            label="Remove key"
            title={`Remove the key for ${label}?`}
            action="Remove"
            disabled={disabled}
            onConfirm={remove}
        >
            This deletes the saved key.{' '}
            {worksWithout
                ? `${label} stays chosen and is free without one, up to its limit a day.`
                : `${label} stays chosen, but searches fail until you enter a new one.`}
        </ConfirmButton>
    );
}

function paidNote(count: number | null): string {
    return count
        ? `In the last 30 days, this install paid for ${count.toLocaleString('en')}.`
        : 'None were paid for in the last 30 days.';
}

/** For whoever can’t change it. */
function About({ service }: { service: SearchService }) {
    const { label, about } = aboutOf(service);

    return (
        <div className="rounded-xl border px-4 py-3 text-body">
            <p className="font-medium">{label}</p>
            <p className="mt-1 text-muted-foreground">{about}</p>
        </div>
    );
}

function aboutOf(service: SearchService) {
    return SERVICES.find(({ id }) => id === service) ?? SERVICES[0];
}
