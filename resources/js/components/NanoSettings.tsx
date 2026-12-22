import { Link, useForm } from '@inertiajs/react';
import type { FormEvent } from 'react';

import Field, { buttonClass, inputClass } from '@/components/Field';

export interface Nano {
    id: number;
    name: string;
    job: string;
    memory: string;
    auto_approve: boolean;
}

export default function NanoSettings({ nano, busy }: { nano: Nano; busy: boolean }) {
    const { data, setData, put, processing, errors, recentlySuccessful } = useForm({
        name: nano.name,
        job: nano.job,
        memory: nano.memory,
        auto_approve: nano.auto_approve,
    });

    function submit(event: FormEvent) {
        event.preventDefault();
        put(`/nanos/${nano.id}`, { preserveScroll: true });
    }

    return (
        <form onSubmit={submit} className="space-y-5">
            <Field label="Name" error={errors.name}>
                {(id) => (
                    <input
                        id={id}
                        value={data.name}
                        maxLength={60}
                        required
                        onChange={(event) => setData('name', event.target.value)}
                        className={inputClass}
                    />
                )}
            </Field>
            <Field label="Job" error={errors.job}>
                {(id) => (
                    <textarea
                        id={id}
                        value={data.job}
                        rows={4}
                        maxLength={4000}
                        required
                        onChange={(event) => setData('job', event.target.value)}
                        className={inputClass}
                    />
                )}
            </Field>
            <Field label="Memory" hint="It adds to this itself. Edit or clear anything." error={errors.memory}>
                {(id) => (
                    <textarea
                        id={id}
                        value={data.memory}
                        rows={5}
                        maxLength={8000}
                        onChange={(event) => setData('memory', event.target.value)}
                        className={inputClass}
                    />
                )}
            </Field>
            <label className="flex items-start gap-3">
                <input
                    type="checkbox"
                    checked={data.auto_approve}
                    onChange={(event) => setData('auto_approve', event.target.checked)}
                    className="mt-1 size-4 accent-rust"
                />
                <span>Run commands without asking me</span>
            </label>
            <div className="flex items-center justify-between gap-4">
                <button type="submit" disabled={processing || busy} className={buttonClass}>
                    {recentlySuccessful ? 'Saved' : 'Save'}
                </button>
                <Link
                    href={`/nanos/${nano.id}`}
                    method="delete"
                    as="button"
                    type="button"
                    disabled={busy}
                    onBefore={() => window.confirm(`Delete ${nano.name}, its chat and all its files?`)}
                    className="text-rust underline-offset-4 hover:underline disabled:opacity-50"
                >
                    Delete nano
                </Link>
            </div>
        </form>
    );
}
