import { Head, Link, usePage } from '@inertiajs/react';
import { PlusIcon } from 'lucide-react';
import { useState } from 'react';

import Problem from '@/components/Problem';
import LearningSwitch from '@/components/skills/LearningSwitch';
import SkillSwitch from '@/components/skills/SkillSwitch';
import { Button } from '@/components/ui/button';
import { whoHas } from '@/lib/skills';
import type { Pickable, SharedProps, Skill, SkillChoice } from '@/lib/types';

interface Props {
    skills: Skill[];
    /** Skills that come with the server and aren't theirs yet. */
    starters: SkillChoice[];
    nanosLearn: boolean;
}

export default function Skills({ skills, starters, nanosLearn }: Props) {
    const [problem, setProblem] = useState<string>();

    return (
        <section aria-labelledby="skills">
            <Head title="Skills" />
            <h2 id="skills" className="mb-1 text-heading3 font-medium">
                Skills
            </h2>
            <p className="mb-4 text-body text-muted-foreground">
                Steps for tasks that come back. A nano loads one when it fits, or when you start a
                message with / and its name. You can also tell a nano to save what it just did as a
                skill.
            </p>
            <Problem text={problem} className="mb-4" />
            {skills.length > 0 && (
                <ul className="mb-4 space-y-3">
                    {skills.map((skill) => (
                        <SkillRow key={skill.id} skill={skill} onProblem={setProblem} />
                    ))}
                </ul>
            )}
            <div className="flex flex-wrap gap-2">
                <Button nativeButton={false} render={<Link href="/settings/skills/new" />}>
                    <PlusIcon /> New skill
                </Button>
                <Button
                    variant="outline"
                    nativeButton={false}
                    render={<Link href="/settings/skills/github" />}
                >
                    Add from GitHub
                </Button>
            </div>
            <div className="mt-8">
                <LearningSwitch isOn={nanosLearn} />
            </div>
            {starters.length > 0 && <Starters starters={starters} />}
        </section>
    );
}

function Starters({ starters }: { starters: SkillChoice[] }) {
    return (
        <section aria-labelledby="starters" className="mt-10">
            <h3 id="starters" className="mb-1 text-body-lg font-medium">
                Starter skills
            </h3>
            <p className="mb-4 text-body text-muted-foreground">
                Read one, and add it if you like it. No nano has it before that.
            </p>
            <ul className="divide-y overflow-hidden rounded-xl border">
                {starters.map(({ name, description }) => (
                    <li key={name}>
                        <Link
                            href={`/settings/skills/starters/${name}`}
                            className="block px-4 py-3 -outline-offset-2 hover:bg-accent"
                        >
                            <span className="block text-body font-medium">{name}</span>
                            <span className="block text-body-sm">{description}</span>
                        </Link>
                    </li>
                ))}
            </ul>
        </section>
    );
}

interface RowProps {
    skill: Skill;
    onProblem: (problem: string | undefined) => void;
}

function SkillRow({ skill, onProblem }: RowProps) {
    const { crew, nanos } = usePage<SharedProps & { nanos: Pickable[] }>().props;
    const author = crew.find(({ id }) => id === skill.author_id);
    const about = [
        whoHas(skill, nanos),
        skill.source && `from ${skill.source.repository}`,
        author && `written by ${author.name}`,
    ];

    return (
        <li className="flex items-center gap-4 rounded-xl border pr-4 has-[a:hover]:bg-accent">
            <Link
                href={`/settings/skills/${skill.id}`}
                className="min-w-0 flex-1 rounded-xl p-3 pl-4"
            >
                <span className="block truncate text-body font-medium">{skill.name}</span>
                <span className="line-clamp-2 text-body-sm wrap-anywhere">{skill.description}</span>
                <span className="block truncate text-body-sm text-muted-foreground">
                    {about.filter(Boolean).join(', ')}
                </span>
                {skill.unchecked && <span className="block text-body-sm">Not checked yet</span>}
            </Link>
            <SkillSwitch skill={skill} only="skills" onProblem={onProblem} />
        </li>
    );
}
