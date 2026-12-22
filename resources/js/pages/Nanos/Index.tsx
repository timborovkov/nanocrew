import { Form, Head, Link, usePage } from '@inertiajs/react';

import Field, { buttonClass, inputClass } from '@/components/Field';
import Glyph from '@/components/Glyph';

interface Nano {
    id: number;
    name: string;
    job: string;
}

export default function Index({ nanos }: { nanos: Nano[] }) {
    const { userName } = usePage<{ userName: string }>().props;

    return (
        <main className="mx-auto max-w-5xl px-5 py-8">
            <Head title="Your crew" />
            <header className="flex items-center justify-between gap-4 border-b border-line pb-5">
                <h1 className="text-2xl font-semibold tracking-tight">{userName}’s crew</h1>
                <Link href="/logout" method="post" as="button" className="text-muted hover:text-ink">
                    Log out
                </Link>
            </header>
            <div className="grid gap-10 py-8 md:grid-cols-[1fr_20rem]">
                <section aria-label="Nanos">
                    {nanos.length === 0 ? (
                        <p className="max-w-prose text-muted">
                            No nanos yet. Give one a name and a job, and it gets its own memory and computer.
                        </p>
                    ) : (
                        <ul className="divide-y divide-line">
                            {nanos.map((nano) => (
                                <li key={nano.id}>
                                    <Link
                                        href={`/nanos/${nano.id}`}
                                        className="group flex items-start gap-4 py-4 outline-none focus-visible:ring-2 focus-visible:ring-rust"
                                    >
                                        <Glyph seed={nano.id} className="size-11" />
                                        <span className="min-w-0">
                                            <span className="block text-lg font-medium group-hover:text-rust">
                                                {nano.name}
                                            </span>
                                            <span className="line-clamp-2 text-muted">{nano.job}</span>
                                        </span>
                                    </Link>
                                </li>
                            ))}
                        </ul>
                    )}
                </section>
                <section aria-labelledby="new-nano">
                    <h2 id="new-nano" className="mb-4 text-lg font-medium">
                        New nano
                    </h2>
                    <Form action="/nanos" method="post" className="space-y-5">
                        {({ errors, processing }) => (
                            <>
                                <Field label="Name" error={errors.name}>
                                    {(id) => (
                                        <input
                                            id={id}
                                            name="name"
                                            maxLength={60}
                                            required
                                            placeholder="Pip"
                                            className={inputClass}
                                        />
                                    )}
                                </Field>
                                <Field label="Job" error={errors.job}>
                                    {(id) => (
                                        <textarea
                                            id={id}
                                            name="job"
                                            rows={4}
                                            maxLength={4000}
                                            required
                                            placeholder="Turn my rough notes into tidy Markdown files."
                                            className={inputClass}
                                        />
                                    )}
                                </Field>
                                <button type="submit" disabled={processing} className={buttonClass}>
                                    Create nano
                                </button>
                            </>
                        )}
                    </Form>
                </section>
            </div>
        </main>
    );
}
