import { Head, Link, useForm } from '@inertiajs/react';
import type { FormEvent } from 'react';

import NanoChoice from '@/components/connections/NanoChoice';
import Field from '@/components/Field';
import Problem from '@/components/Problem';
import BackTo from '@/components/settings/BackTo';
import LeftOut from '@/components/skills/LeftOut';
import SkillText from '@/components/skills/SkillText';
import { Button } from '@/components/ui/button';
import { Input } from '@/components/ui/input';
import type { Access } from '@/lib/connections';
import { reveal } from '@/lib/reveal';
import { lookAt, sourceLink } from '@/lib/skills';
import type { Looked, SkillPreview } from '@/lib/types';

interface Props {
    address: string;
    looked: Looked | null;
}

export default function ImportSkill({ address, looked }: Props) {
    const problem = looked?.kind === 'nothing' ? looked.problem : undefined;

    return (
        <div className="space-y-6">
            <Head title="Add a skill from GitHub" />
            <BackTo href="/settings/skills" label="Skills" />
            <h2 className="text-heading3 font-medium">Add from GitHub</h2>
            <AddressForm
                key={address}
                address={address}
                problem={problem}
                found={looked !== null && looked.kind !== 'nothing'}
            />
            {looked?.kind === 'several' && <Several address={address} folders={looked.folders} />}
            {looked?.kind === 'one' && (
                <Preview key={looked.preview.fingerprint} preview={looked.preview} />
            )}
        </div>
    );
}

interface AddressProps {
    address: string;
    problem?: string;
    /** Whether what's there shows below, with a next step of its own. */
    found: boolean;
}

function AddressForm({ address, problem, found }: AddressProps) {
    const { data, setData, get, processing } = useForm({ address });

    function look(event: FormEvent) {
        event.preventDefault();
        get('/settings/skills/github', { preserveScroll: 'errors' });
    }

    return (
        <form onSubmit={look} className="space-y-3">
            <Field
                label="Link to a repository or folder"
                hint="It has to be public. Nothing is added until you’ve seen it."
                error={problem}
            >
                {(control) => (
                    <Input
                        {...control}
                        value={data.address}
                        autoComplete="off"
                        placeholder="https://github.com/owner/repository"
                        required
                        onChange={({ target }) => setData('address', target.value)}
                    />
                )}
            </Field>
            <Button type="submit" variant={found ? 'outline' : 'default'} disabled={processing}>
                {processing ? 'Looking' : 'Look inside'}
            </Button>
        </form>
    );
}

function Several({ address, folders }: { address: string; folders: string[] }) {
    return (
        <section aria-labelledby="several" className="space-y-3">
            <h3 id="several" className="text-body-lg font-medium">
                {folders.length} skills there
            </h3>
            <ul className="divide-y rounded-xl border">
                {folders.map((folder) => (
                    <li key={folder}>
                        <Link
                            href={lookAt(address, folder)}
                            className="block px-4 py-3 text-body wrap-anywhere hover:bg-accent"
                        >
                            {reveal(folder || 'The repository itself')}
                        </Link>
                    </li>
                ))}
            </ul>
        </section>
    );
}

function Preview({ preview }: { preview: SkillPreview }) {
    const { source, contents, left_out, fingerprint } = preview;
    const initial: Access = { all_nanos: true, nano_ids: [] };
    const form = useForm({ ...initial, ...source, seen: fingerprint });
    const errors: Partial<Record<string, string>> = form.errors;
    const problem = Object.values(errors)[0];

    function add() {
        form.transform(({ all_nanos, nano_ids, ...found }) => ({
            ...found,
            nano_ids: all_nanos ? null : nano_ids,
        }));
        form.post('/settings/skills/github', { preserveScroll: 'errors' });
    }

    return (
        <section aria-labelledby="preview" className="space-y-5 border-t pt-6">
            <div className="space-y-1">
                <h3 id="preview" className="text-body-lg font-medium wrap-anywhere">
                    {contents.name}
                </h3>
                <p className="text-body-sm wrap-anywhere text-muted-foreground">
                    <a
                        href={sourceLink(source)}
                        target="_blank"
                        rel="noreferrer"
                        className="underline underline-offset-4 hover:text-foreground"
                    >
                        {[source.repository, source.folder].filter(Boolean).join('/')}
                    </a>
                    , commit {source.revision.slice(0, 7)}
                </p>
            </div>
            <p className="text-body">
                Someone else wrote this. Read all of it, files too, because your nanos will follow
                it.
            </p>
            <SkillText contents={contents} />
            <LeftOut files={left_out} />
            <fieldset className="space-y-2">
                <legend className="text-body font-medium text-muted-foreground">
                    Who may use it
                </legend>
                <NanoChoice
                    access={form.data}
                    onChange={(access) => form.setData((fields) => ({ ...fields, ...access }))}
                />
            </fieldset>
            <Problem text={problem} />
            <Button disabled={form.processing} onClick={add}>
                Add skill
            </Button>
        </section>
    );
}
