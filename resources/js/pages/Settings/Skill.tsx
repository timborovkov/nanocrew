import { Head, Link, router } from '@inertiajs/react';
import { useState } from 'react';

import ConfirmButton from '@/components/ConfirmButton';
import Problem from '@/components/Problem';
import BackTo from '@/components/settings/BackTo';
import EditSkill from '@/components/skills/EditSkill';
import SkillAccess from '@/components/skills/SkillAccess';
import SkillSwitch from '@/components/skills/SkillSwitch';
import SkillText from '@/components/skills/SkillText';
import UncheckedSkill from '@/components/skills/UncheckedSkill';
import { Button } from '@/components/ui/button';
import { sourceLink, telegramNote } from '@/lib/skills';
import type { Skill as SkillCard, SkillContents, SkillSource } from '@/lib/types';

interface Props {
    skill: SkillCard;
    contents: SkillContents;
    fingerprint: string;
}

export default function Skill({ skill, contents, fingerprint }: Props) {
    const text = { id: skill.id, contents, fingerprint };

    return (
        <div className="space-y-8">
            <Head title={skill.name} />
            <Heading skill={skill} />
            {skill.unchecked && <UncheckedSkill key={fingerprint} {...text} />}
            {skill.source ? (
                <section aria-label="Contents" className="space-y-5">
                    <Source id={skill.id} source={skill.source} />
                    <SkillText contents={contents} />
                </section>
            ) : (
                <EditSkill key={`${skill.id}-${fingerprint}`} {...text} />
            )}
            <SkillAccess skill={skill} />
            <ConfirmButton
                label="Delete skill"
                title={`Delete ${skill.name}?`}
                action="Delete"
                onConfirm={() => router.delete(`/settings/skills/${skill.id}`)}
            >
                Your nanos can’t use it any more. Copies of its files stay on a nano’s computer
                until it loads another skill.
            </ConfirmButton>
        </div>
    );
}

function Heading({ skill }: { skill: SkillCard }) {
    const [problem, setProblem] = useState<string>();
    // The editor says it under the name, but a skill from GitHub has none...
    const note = skill.source && telegramNote(skill.name);

    return (
        <header className="space-y-3">
            <BackTo href="/settings/skills" label="Skills" />
            <div className="flex items-center justify-between gap-4">
                <h2 className="min-w-0 text-heading3 font-medium wrap-anywhere">{skill.name}</h2>
                <SkillSwitch skill={skill} only="skill" onProblem={setProblem} />
            </div>
            {!skill.active && (
                <p className="text-body text-muted-foreground">
                    This is off, so no nano can use it.
                </p>
            )}
            {note && <p className="text-body text-muted-foreground">{note}</p>}
            <Problem text={problem} />
        </header>
    );
}

function Source({ id, source }: { id: number; source: SkillSource }) {
    return (
        <div className="space-y-3">
            <p className="text-body wrap-anywhere text-muted-foreground">
                From{' '}
                <a
                    href={sourceLink(source)}
                    target="_blank"
                    rel="noreferrer"
                    className="underline underline-offset-4 hover:text-foreground"
                >
                    {[source.repository, source.folder].filter(Boolean).join('/')}
                </a>
                , at commit {source.revision.slice(0, 7)}. It stays that way until you update it.
            </p>
            <Button
                variant="outline"
                nativeButton={false}
                render={<Link href={`/settings/skills/${id}/update`} />}
            >
                Look for changes
            </Button>
        </div>
    );
}
