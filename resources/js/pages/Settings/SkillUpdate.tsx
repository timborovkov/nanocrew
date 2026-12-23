import { Head, useForm } from '@inertiajs/react';

import Problem from '@/components/Problem';
import BackToSkills from '@/components/skills/BackToSkills';
import LeftOut from '@/components/skills/LeftOut';
import { Button } from '@/components/ui/button';
import { changesIn } from '@/lib/skills';
import type { Change } from '@/lib/skills';
import type { Looked, Skill, SkillContents, SkillPreview } from '@/lib/types';

interface Props {
    skill: Skill;
    contents: SkillContents;
    fingerprint: string;
    latest: Looked;
}

/** What changed on GitHub since a skill was added. */
export default function SkillUpdate({ skill, contents, fingerprint, latest }: Props) {
    const version = latest.kind === 'one' ? latest.preview : undefined;
    const changes = version ? changesIn(contents, version.contents) : [];

    return (
        <div className="space-y-6">
            <Head title={`Update ${skill.name}`} />
            <BackToSkills href={`/settings/skills/${skill.id}`} label={skill.name} />
            <h2 className="text-heading3 font-medium wrap-anywhere">Update {skill.name}</h2>
            {latest.kind === 'nothing' && <Problem text={latest.problem} />}
            {version && changes.length === 0 && (
                <p className="text-body">Nothing changed since you added it.</p>
            )}
            {version && changes.length > 0 && (
                <Changes
                    key={version.fingerprint}
                    id={skill.id}
                    changes={changes}
                    latest={version}
                    replaces={fingerprint}
                />
            )}
        </div>
    );
}

interface ChangesProps {
    id: number;
    changes: Change[];
    latest: SkillPreview;
    replaces: string;
}

function Changes({ id, changes, latest, replaces }: ChangesProps) {
    const { source, left_out, fingerprint } = latest;
    const { put, processing, errors } = useForm({
        revision: source.revision,
        seen: fingerprint,
        replaces,
    });
    const shown: Partial<Record<string, string>> = errors;
    const problem = Object.values(shown)[0];

    return (
        <>
            <p className="text-body">
                This is what’s different at commit {source.revision.slice(0, 7)}. Someone else wrote
                it, so read it first.
            </p>
            {changes.map(({ title, lines }) => (
                <section key={title} aria-label={title} className="space-y-1.5">
                    <h3 className="text-body font-medium wrap-anywhere text-muted-foreground">
                        {title}
                    </h3>
                    <pre
                        tabIndex={0}
                        aria-label={`Changes in ${title}`}
                        className="max-h-96 overflow-auto rounded-lg border p-4 font-mono text-body-sm break-words whitespace-pre-wrap outline-none focus-visible:ring-3 focus-visible:ring-ring/50"
                    >
                        {lines}
                    </pre>
                </section>
            ))}
            <LeftOut files={left_out} />
            <Problem text={problem} />
            <Button
                disabled={processing}
                onClick={() => put(`/settings/skills/${id}/update`, { preserveScroll: 'errors' })}
            >
                Update skill
            </Button>
        </>
    );
}
