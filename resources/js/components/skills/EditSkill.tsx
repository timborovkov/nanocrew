import { useForm } from '@inertiajs/react';
import type { FormEvent } from 'react';

import SkillFields from '@/components/skills/SkillFields';
import { Button } from '@/components/ui/button';
import type { SkillContents } from '@/lib/types';

interface Props {
    id: number;
    contents: SkillContents;
    fingerprint: string;
}

/** Rewrites a skill that isn't from GitHub. */
export default function EditSkill({ id, contents, fingerprint }: Props) {
    const { name, description, steps, files } = contents;
    const form = useForm({ name, description, steps, files, seen: fingerprint });

    function submit(event: FormEvent) {
        event.preventDefault();
        form.put(`/settings/skills/${id}`, { preserveScroll: true });
    }

    return (
        <form autoComplete="off" onSubmit={submit} className="space-y-4">
            <SkillFields
                contents={form.data}
                errors={form.errors}
                onChange={(changed) => form.setData((fields) => ({ ...fields, ...changed }))}
            />
            <Button type="submit" disabled={form.processing || !form.isDirty}>
                Save
            </Button>
        </form>
    );
}
