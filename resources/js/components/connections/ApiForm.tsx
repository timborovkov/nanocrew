import { useForm } from '@inertiajs/react';
import type { FormEvent } from 'react';

import NanoChoice from '@/components/connections/NanoChoice';
import WayInFields from '@/components/connections/WayInFields';
import Choice from '@/components/Choice';
import Field from '@/components/Field';
import Problem from '@/components/Problem';
import { Button } from '@/components/ui/button';
import { Input } from '@/components/ui/input';
import { whatItOffers } from '@/lib/apis';
import type { ApiPreview, Source } from '@/lib/apis';
import { SIGN_IN_OPTIONS } from '@/lib/connections';
import type { Access } from '@/lib/connections';
import { reveal } from '@/lib/reveal';

const WAYS_IN = SIGN_IN_OPTIONS.filter(({ value }) => value !== 'oauth');

/** The page changed under whoever pressed the button, so this is where they go on. */
function focus(form: HTMLFormElement | null) {
    form?.focus();
}

interface Props {
    source: Source;
    preview: ApiPreview;
    /** Who gets it, unless they pick others. */
    access: Access;
    onBack: () => void;
}

/** Connects an API after its owner saw what its description says. */
export default function ApiForm({ source, preview, access, onBack }: Props) {
    const { elsewhere, advice } = preview;
    const form = useForm({
        name: reveal(preview.title).slice(0, 60),
        address: preview.address ?? '',
        sign_in: preview.sign_in,
        header_name: preview.header_name ?? '',
        secret: '',
        ...access,
    });
    const { data, setData, processing } = form;
    const errors: Partial<Record<string, string>> = form.errors;

    function submit(event: FormEvent) {
        event.preventDefault();

        form.transform(({ all_nanos, nano_ids, ...fields }) => ({
            ...fields,
            ...source,
            nano_ids: all_nanos ? null : nano_ids,
        }));
        form.post('/settings/connections/apis', { preserveScroll: true });
    }

    return (
        <form
            ref={focus}
            tabIndex={-1}
            aria-label="What the description says"
            onSubmit={submit}
            className="space-y-4 rounded-xl border p-4 outline-none"
        >
            <ul aria-label="What it offers" className="list-disc space-y-1 pl-5 text-body">
                {whatItOffers(preview).map((line) => (
                    <li key={line}>{line}</li>
                ))}
            </ul>
            <p className="text-body-sm text-muted-foreground">
                Going by its description, which someone else wrote. Your nanos ask before they use
                any of them, until you say otherwise.
            </p>
            <Field label="Name" error={errors.name}>
                {(control) => (
                    <Input
                        {...control}
                        value={data.name}
                        autoComplete="off"
                        maxLength={60}
                        required
                        onChange={(event) => setData('name', event.target.value)}
                    />
                )}
            </Field>
            <Field
                label="Address of the API"
                hint="Everything your nanos send goes here, and so does the token or header."
                error={errors.address}
            >
                {(control) => (
                    <Input
                        {...control}
                        value={data.address}
                        inputMode="url"
                        autoComplete="off"
                        spellCheck={false}
                        placeholder="https://"
                        maxLength={2000}
                        required
                        onChange={(event) => setData('address', event.target.value)}
                    />
                )}
            </Field>
            {elsewhere && (
                <p className="text-body-sm wrap-anywhere">
                    The description says the API is at {reveal(elsewhere)}, and that’s not where the
                    description is from. Only go on if you know that address.
                </p>
            )}
            <Field label="How to sign in" hint={advice ?? undefined} error={errors.sign_in}>
                {(control) => (
                    <Choice
                        {...control}
                        value={data.sign_in}
                        options={WAYS_IN}
                        onChange={(value) => setData('sign_in', value)}
                    />
                )}
            </Field>
            <WayInFields
                signIn={data.sign_in}
                header_name={data.header_name}
                secret={data.secret}
                errors={errors}
                onChange={(field, value) => setData(field, value)}
            />
            <fieldset>
                <legend className="mb-2 text-body font-medium">Who may use it</legend>
                <NanoChoice
                    access={data}
                    onChange={(chosen) => setData((fields) => ({ ...fields, ...chosen }))}
                />
            </fieldset>
            <Problem text={errors.place ?? errors.text} />
            <div className="flex gap-2">
                <Button type="submit" disabled={processing}>
                    {processing ? 'Connecting' : 'Connect'}
                </Button>
                <Button type="button" variant="ghost" onClick={onBack}>
                    Use another description
                </Button>
            </div>
        </form>
    );
}
