import { Head, useForm } from '@inertiajs/react';

import NanoChoice from '@/components/connections/NanoChoice';
import Problem from '@/components/Problem';
import BackTo from '@/components/settings/BackTo';
import SkillText from '@/components/skills/SkillText';
import { Button } from '@/components/ui/button';
import type { Access } from '@/lib/connections';
import type { SkillContents } from '@/lib/types';

interface Props {
    contents: SkillContents;
    fingerprint: string;
}

export default function StarterSkill({ contents, fingerprint }: Props) {
    const initial: Access = { all_nanos: true, nano_ids: [] };
    const form = useForm(initial);
    const errors: Partial<Record<string, string>> = form.errors;

    function add() {
        form.transform(({ all_nanos, nano_ids }) => ({
            seen: fingerprint,
            nano_ids: all_nanos ? null : nano_ids,
        }));
        form.post(`/settings/skills/starters/${contents.name}`, { preserveScroll: 'errors' });
    }

    return (
        <div className="space-y-6">
            <Head title={contents.name} />
            <BackTo href="/settings/skills" label="Skills" />
            <div className="space-y-1">
                <h2 className="text-heading3 font-medium">{contents.name}</h2>
                <p className="text-body text-muted-foreground">
                    A starter skill. Once you add it, it’s yours to change or delete.
                </p>
            </div>
            <SkillText contents={contents} />
            <fieldset className="space-y-2">
                <legend className="text-body font-medium text-muted-foreground">
                    Who may use it
                </legend>
                <NanoChoice access={form.data} onChange={form.setData} />
            </fieldset>
            <Problem text={Object.values(errors)[0]} />
            <Button disabled={form.processing} onClick={add}>
                Add skill
            </Button>
        </div>
    );
}
