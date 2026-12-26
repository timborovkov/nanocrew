import { Head, Link, useForm } from '@inertiajs/react';
import type { FormEvent } from 'react';

import NanoChoice from '@/components/connections/NanoChoice';
import BackTo from '@/components/settings/BackTo';
import SkillFields from '@/components/skills/SkillFields';
import { Button } from '@/components/ui/button';
import type { Access } from '@/lib/connections';
import type { SkillContents } from '@/lib/types';

const EMPTY: SkillContents & Access = {
    name: '',
    description: '',
    steps: '',
    files: [],
    all_nanos: true,
    nano_ids: [],
};

export default function NewSkill() {
    const { data, setData, transform, post, processing, errors } = useForm(EMPTY);
    const change = (changed: Partial<typeof EMPTY>) =>
        setData((fields) => ({ ...fields, ...changed }));

    function submit(event: FormEvent) {
        event.preventDefault();
        transform(({ all_nanos, nano_ids, ...contents }) => ({
            ...contents,
            nano_ids: all_nanos ? null : nano_ids,
        }));
        post('/settings/skills', { preserveScroll: 'errors' });
    }

    return (
        <form autoComplete="off" onSubmit={submit} className="space-y-4">
            <Head title="New skill" />
            <BackTo href="/settings/skills" label="Skills" />
            <h2 className="text-heading3 font-medium">New skill</h2>
            <SkillFields contents={data} errors={errors} onChange={change} />
            <fieldset className="space-y-2">
                <legend className="text-body font-medium">Who may use it</legend>
                <NanoChoice access={data} onChange={change} />
            </fieldset>
            <div className="flex gap-2">
                <Button type="submit" disabled={processing}>
                    Save
                </Button>
                <Button
                    variant="ghost"
                    nativeButton={false}
                    render={<Link href="/settings/skills" />}
                >
                    Cancel
                </Button>
            </div>
        </form>
    );
}
