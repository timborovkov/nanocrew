import { Head, router } from '@inertiajs/react';
import { DownloadIcon, UploadIcon } from 'lucide-react';
import { useId, useRef, useState } from 'react';

import ConfirmButton from '@/components/ConfirmButton';
import Records from '@/components/lists/Records';
import PageHeader from '@/components/PageHeader';
import Problem from '@/components/Problem';
import { Button } from '@/components/ui/button';
import { buttonVariants } from '@/components/ui/button-variants';
import { useListProps } from '@/lib/feed';
import type { ListView } from '@/lib/records';
import { reveal } from '@/lib/reveal';
import { inBackground, orSay } from '@/lib/saves';
import { shortTime } from '@/lib/time';

interface Props {
    list: { id: number; name: string };
    view: ListView;
    /** What can still be brought back, the last deletion first. */
    deletions: Deletion[];
    /** What files added lately, the last one first. */
    imports: { id: string; added_at: string; records: number }[];
    mayDelete: boolean;
}

/** What one run or one click deleted. */
interface Deletion {
    id: string | null;
    deleted_at: string;
    /** How many there are. For many, `records` only has the first ones. */
    count: number;
    records: { id: number; title: string }[];
}

const PROPS = ['list', 'view', 'deletions', 'imports'];

/** A list by itself, to look through and to take in or out as a file. */
export default function Show({ list, view, deletions, imports, mayDelete }: Props) {
    const [error, setError] = useState<string>();
    const name = reveal(list.name);

    useListProps(PROPS, view.reads);

    return (
        <main className="flex min-w-0 flex-1 flex-col">
            <Head title={name} />
            <PageHeader>
                <h1 className="min-w-0 flex-1 truncate text-body font-medium">{name}</h1>
            </PageHeader>
            <div className="min-h-0 flex-1 overflow-y-auto">
                <div className="mx-auto max-w-3xl space-y-6 px-5 py-8 md:px-8">
                    <p className="text-body text-muted-foreground">
                        Everyone in this space can open this list and see all of it, and so can the
                        nanos here. A page that shows only some fields, or has no button to delete,
                        guides people but keeps nothing from them. To change what’s in the list, use
                        a page that shows it, or ask a nano.
                    </p>
                    <Problem text={error} />
                    <Records view={view} name={name} />
                    {deletions.length > 0 && (
                        <Deletions list={list.id} deletions={deletions} onError={setError} />
                    )}
                    <Files list={list.id} columns={view.fields.map((field) => field.name)} />
                    {imports.length > 0 && (
                        <Imports list={list.id} imports={imports} onError={setError} />
                    )}
                    {mayDelete && (
                        <ConfirmButton
                            label="Delete list"
                            title={`Delete “${name}”?`}
                            action="Delete list"
                            onConfirm={() => router.delete(`/lists/${list.id}`, orSay(setError))}
                        >
                            This deletes all {view.total} records in it, for everyone. Pages that
                            show it stay, without it. You can’t undo it.
                        </ConfirmButton>
                    )}
                </div>
            </div>
        </main>
    );
}

interface DeletionsProps {
    list: number;
    deletions: Deletion[];
    onError: (problem?: string) => void;
}

function Deletions({ list, deletions, onError }: DeletionsProps) {
    const count = deletions.reduce((sum, deletion) => sum + deletion.count, 0);

    return (
        <details>
            <summary className="w-fit cursor-pointer rounded-md text-body font-medium outline-none focus-visible:ring-3 focus-visible:ring-ring/50">
                Recently deleted ({count})
            </summary>
            <ul className="mt-2 divide-y rounded-xl border">
                {deletions.map((deletion) =>
                    deletion.count > 1 ? (
                        <Together
                            key={deletion.id}
                            list={list}
                            deletion={deletion}
                            onError={onError}
                        />
                    ) : (
                        deletion.records.map((record) => (
                            <Row
                                key={record.id}
                                title={reveal(record.title)}
                                at={deletion.deleted_at}
                                action="Restore"
                                onClick={() => restore(list, `records/${record.id}`, onError)}
                            />
                        ))
                    ),
                )}
            </ul>
            <p className="mt-2 text-body-sm text-muted-foreground">Kept for 30 days.</p>
        </details>
    );
}

/** What one run or one click deleted, to bring back at once or one by one. */
function Together({
    list,
    deletion: { id, records, count, deleted_at: at },
    onError,
}: Omit<DeletionsProps, 'deletions'> & { deletion: Deletion }) {
    const first = reveal(records[0]?.title ?? '');

    return (
        <li>
            <ul className="divide-y">
                <Row
                    title={`${first} and ${(count - 1).toLocaleString()} more`}
                    at={at}
                    action="Restore all"
                    onClick={() => restore(list, `deletions/${id}`, onError)}
                />
            </ul>
            <details className="px-3 pb-2">
                <summary className="w-fit cursor-pointer rounded-md text-body-sm text-muted-foreground outline-none focus-visible:ring-3 focus-visible:ring-ring/50">
                    One by one
                </summary>
                <ul className="divide-y">
                    {records.map((record) => (
                        <Row
                            key={record.id}
                            title={reveal(record.title)}
                            action="Restore"
                            onClick={() => restore(list, `records/${record.id}`, onError)}
                        />
                    ))}
                </ul>
                {count > records.length && (
                    <p className="py-2 text-body-sm text-muted-foreground">
                        The first {records.length} of {count.toLocaleString()}.
                    </p>
                )}
            </details>
        </li>
    );
}

interface RowProps {
    title: string;
    at?: string;
    action: string;
    onClick: () => void;
}

function Row({ title, at, action, onClick }: RowProps) {
    return (
        <li className="flex items-center gap-3 px-3 py-2 text-body">
            <span className="min-w-0 flex-1 truncate">{title}</span>
            {at && <span className="text-label text-muted-foreground">{shortTime(at)}</span>}
            <Button
                variant="secondary"
                size="sm"
                aria-label={`${action}: ${title}`}
                onClick={onClick}
            >
                {action}
            </Button>
        </li>
    );
}

function restore(list: number, what: string, onError: DeletionsProps['onError']) {
    router.post(`/lists/${list}/${what}/restore`, {}, quietly(onError));
}

/** For a click that changes the list and says so only when it fails. */
function quietly(onError: DeletionsProps['onError']) {
    return {
        ...inBackground,
        ...orSay(onError),
        only: PROPS,
        onStart: () => onError(undefined),
        onError: (errors: Record<string, string>) => onError(Object.values(errors)[0]),
    };
}

function Imports({
    list,
    imports,
    onError,
}: Omit<DeletionsProps, 'deletions'> & Pick<Props, 'imports'>) {
    const id = useId();

    return (
        <section aria-labelledby={id} className="space-y-3">
            <h2 id={id} className="text-heading3 font-medium">
                Added from files
            </h2>
            <ul className="divide-y rounded-xl border">
                {imports.map(({ id: key, added_at: at, records }) => (
                    <Row
                        key={key}
                        title={records === 1 ? '1 record' : `${records.toLocaleString()} records`}
                        at={at}
                        action="Undo"
                        onClick={() =>
                            router.delete(`/lists/${list}/imports/${key}`, quietly(onError))
                        }
                    />
                ))}
            </ul>
            <p className="text-body-sm text-muted-foreground">
                Undo takes out everything a file added, also what someone changed since. You can
                bring it back from what was deleted.
            </p>
        </section>
    );
}

function Files({ list, columns }: { list: number; columns: string[] }) {
    const id = useId();
    const picker = useRef<HTMLInputElement>(null);
    const [saving, setSaving] = useState(false);
    const [error, setError] = useState<string>();
    /** What was left out of the last file, once it's in. */
    const [leftOut, setLeftOut] = useState<string[]>();

    function load(file: File | undefined) {
        if (!file) {
            return;
        }

        router.post(
            `/lists/${list}/import`,
            { file },
            {
                ...inBackground,
                ...orSay(setError),
                only: PROPS,
                forceFormData: true,
                onStart: () => {
                    setSaving(true);
                    setLeftOut(undefined);
                    setError(undefined);
                },
                onFinish: () => setSaving(false),
                onSuccess: ({ flash }) =>
                    setLeftOut((flash.left_out as string[] | undefined) ?? []),
                onError: (errors) => setError(errors.file ?? Object.values(errors)[0]),
            },
        );
    }

    return (
        <section aria-labelledby={id} className="space-y-3">
            <h2 id={id} className="text-heading3 font-medium">
                CSV file
            </h2>
            <p className="text-body text-muted-foreground">
                A file you add has its columns in the first row: {columns.map(reveal).join(', ')}.
                Your nanos treat what comes from a file as something from outside.
            </p>
            <div className="flex flex-wrap gap-2">
                <a
                    href={`/lists/${list}/export`}
                    download
                    className={buttonVariants({ variant: 'secondary' })}
                >
                    <DownloadIcon /> Export
                </a>
                <Button
                    variant="secondary"
                    disabled={saving}
                    onClick={() => picker.current?.click()}
                >
                    <UploadIcon /> Import
                </Button>
                <input
                    ref={picker}
                    type="file"
                    accept=".csv,text/csv"
                    aria-label="CSV file"
                    className="hidden"
                    onChange={(event) => {
                        load(event.target.files?.[0]);
                        event.target.value = '';
                    }}
                />
            </div>
            <Problem text={error} />
            {leftOut && (
                <div role="status" className="space-y-1 text-body text-muted-foreground">
                    <p>
                        {leftOut.length === 0
                            ? 'Added everything in the file.'
                            : 'Added what’s in the file, except for this:'}
                    </p>
                    {leftOut.map((line) => (
                        <p key={line}>{reveal(line)}</p>
                    ))}
                </div>
            )}
        </section>
    );
}
