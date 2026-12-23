import { Head, useForm } from '@inertiajs/react';
import { useState } from 'react';
import type { FormEvent } from 'react';

import Choice from '@/components/Choice';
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

const OPTIONS = SERVICES.map(({ id, label }) => ({ value: id, label }));

export default function Search({ manages, ...current }: Props) {
    return (
        <section aria-labelledby="search">
            <Head title="Web search" />
            <h2 id="search" className="mb-1 text-heading3 font-medium">
                Web search
            </h2>
            <p className="mb-4 text-body text-muted-foreground">
                Nanos search the web and read pages without starting their computer. If it has no
                internet access, they can’t read pages on Never ask, because nobody would see where
                they go.{' '}
                {manages
                    ? 'You choose where searches on this install go.'
                    : 'This is where your nanos’ searches go.'}
            </p>
            {manages ? (
                <SearchForm {...current} />
            ) : (
                <>
                    <About service={current.service} />
                    <p className="mt-4 text-body">Whoever installed Nanocrew can change this.</p>
                </>
            )}
        </section>
    );
}

function SearchForm({ service, address, hasKey, shared, paidLookups }: Omit<Props, 'manages'>) {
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
    const chosen = SERVICES.find(({ id }) => id === data.service);
    // Without a key it's free, so there's nothing to share...
    const costs = chosen?.wants === 'key' && (keepsKey || data.key !== '');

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
                        options={OPTIONS}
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
            <About service={data.service} />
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
                <SecretField
                    label={keyLabel(keepsKey, chosen.optional)}
                    hint={
                        keepsKey
                            ? 'Leave it empty to keep the one that’s saved.'
                            : 'You can’t see it again.'
                    }
                    value={data.key}
                    error={errors.key}
                    required={!keepsKey && !chosen.optional}
                    onChange={(key) => setData('key', key)}
                />
            )}
            {costs && (
                <SwitchField
                    label="Other people’s nanos may use this too, at your cost"
                    hint="While this is off, their searches go to Keenable, which is free and keeps the words."
                    checked={data.shared}
                    onChange={(next) => setData('shared', next)}
                />
            )}
            {chosen?.wants === 'key' && (
                <p className="text-body-sm text-muted-foreground">
                    Each request gets up to 10 paid searches and pages, together with everything it
                    leads to, such as work for other nanos. {paidNote(paidLookups)}
                </p>
            )}
            <div className="flex items-center gap-3">
                <Button type="submit" disabled={processing}>
                    Save
                </Button>
                <p role="status" className="text-body-sm text-muted-foreground">
                    {recentlySuccessful && !isDirty ? 'Saved' : ''}
                </p>
            </div>
        </form>
    );
}

function keyLabel(keepsKey: boolean, optional = false): string {
    const label = keepsKey ? 'New API key' : 'API key';

    return optional && !keepsKey ? `${label} (optional)` : label;
}

function paidNote(count: number | null): string {
    return count
        ? `In the last 30 days, this install paid for ${count.toLocaleString('en')}.`
        : 'None were paid for in the last 30 days.';
}

/** What it means to search with a service, before anyone does. */
function About({ service }: { service: SearchService }) {
    const { label, about } = SERVICES.find(({ id }) => id === service) ?? SERVICES[0];

    return (
        <div className="rounded-xl border px-4 py-3 text-body">
            <p className="font-medium">{label}</p>
            <p className="mt-1 text-muted-foreground">{about}</p>
        </div>
    );
}
