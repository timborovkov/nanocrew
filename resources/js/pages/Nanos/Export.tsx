import { Head, router, useHttp } from '@inertiajs/react';
import { FileDownIcon } from 'lucide-react';
import { useState } from 'react';

import Face from '@/components/Face';
import Everything from '@/components/imports/Everything';
import PageHeader from '@/components/PageHeader';
import Problem from '@/components/Problem';
import { Button } from '@/components/ui/button';
import { download } from '@/lib/artifacts';
import { explainUnread } from '@/lib/imports';
import { pickedIn } from '@/lib/nano-file';
import type { Draft, Picked } from '@/lib/nano-file';
import { reveal } from '@/lib/reveal';
import type { Nano } from '@/lib/types';

interface Props {
    nano: Nano;
    offer: {
        draft: Draft | null;
        /** Why there can't be a file. */
        problem: string | null;
    };
}

/** Everything that could go in a nano's file, before someone saves it to give away. */
export default function Export({ nano, offer: { draft, problem } }: Props) {
    return (
        <div className="flex h-full flex-col">
            <Head title={`Save ${nano.name} as a file`} />
            <PageHeader back={{ href: `/nanos/${nano.id}`, label: `Back to ${nano.name}` }}>
                <h1 className="min-w-0 truncate text-heading3 font-medium">
                    Save {nano.name} as a file
                </h1>
            </PageHeader>
            <div className="min-h-0 flex-1 overflow-y-auto p-5 md:p-8">
                <div className="mx-auto max-w-2xl space-y-8">
                    <Problem text={problem ?? undefined} />
                    {draft && <Contents nano={nano} draft={draft} />}
                </div>
            </div>
        </div>
    );
}

function Contents({ nano, draft }: { nano: Nano; draft: Draft }) {
    const [picked, setPicked] = useState<Picked>();
    const [problem, setProblem] = useState<string>();
    const form = useHttp<{ chosen: string; seen: string }, { name: string; text: string }>({
        chosen: '',
        seen: draft.seen,
    });
    const errors: Partial<Record<string, string>> = form.errors;
    const chosen = pickedIn(draft, picked);

    function save() {
        setProblem(undefined);
        form.transform(() => ({ chosen: [...chosen].join(','), seen: draft.seen }));
        form.post(`/nanos/${nano.id}/export`, {
            onSuccess: ({ name, text }) => download(name, text),
            // It may be another one by now...
            onError: () => router.reload({ only: ['nano', 'offer'] }),
        }).catch((error: unknown) => setProblem(explainUnread(error)));
    }

    return (
        <>
            <div className="space-y-2 text-body text-muted-foreground">
                <p>
                    Someone else can import the file into their own Nanocrew. Its profile always
                    goes in. Tick what else should.
                </p>
                <p>
                    Read it all first, because whoever gets the file can read it too. Only you know
                    whether it names people or says something private.
                </p>
            </div>
            <Profile draft={draft} />
            <Everything
                leaving
                bot={draft}
                chosen={chosen}
                onChange={(ids) => setPicked({ seen: draft.seen, ids })}
            />
            <p className="text-body-sm text-muted-foreground">
                Keys, connections, saved logins, rules, models, chats and files never go in. Keys in
                texts are found by how they look, so make sure none is left.
            </p>
            <Problem text={problem ?? Object.values(errors)[0]} />
            <Button size="lg" disabled={form.processing} onClick={save}>
                <FileDownIcon />
                {form.processing ? 'Saving' : 'Save the file'}
            </Button>
        </>
    );
}

function Profile({ draft }: { draft: Draft }) {
    const { name, role, introduction, job, look, secrets } = draft;

    return (
        <section aria-label="Profile" className="space-y-3">
            <div className="flex items-center gap-3">
                {look && <Face nano={look} className="size-12" />}
                <div className="min-w-0 wrap-anywhere">
                    <h2 className="text-body-lg font-medium">{reveal(name)}</h2>
                    <p className="text-body-sm text-muted-foreground">{reveal(role)}</p>
                </div>
            </div>
            {draft.by_others && (
                <p className="text-body-sm text-warning">
                    Someone else wrote some of this profile, or a nano did. Check that they’re fine
                    with giving it away.
                </p>
            )}
            {draft.had_hidden && (
                <p className="text-body-sm text-warning">
                    There were characters nobody can see. They were taken out.
                </p>
            )}
            {secrets.length > 0 && (
                <p className="text-body-sm wrap-anywhere text-warning">
                    Left out what looked like {reveal(secrets.join(', '))}.
                </p>
            )}
            {introduction && <Words label="What other nanos read about it" text={introduction} />}
            {job && <Words label="Instructions" text={job} />}
        </section>
    );
}

function Words({ label, text }: { label: string; text: string }) {
    return (
        <div className="space-y-1.5">
            <h3 className="text-body-sm text-muted-foreground">{label}</h3>
            <p className="rounded-lg border p-3 text-body-sm wrap-anywhere whitespace-pre-wrap">
                {reveal(text)}
            </p>
        </div>
    );
}
