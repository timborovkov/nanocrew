import { router } from '@inertiajs/react';
import { useState } from 'react';

import NanoChoice from '@/components/connections/NanoChoice';
import Problem from '@/components/Problem';
import type { Access } from '@/lib/connections';
import { NOT_SAVED, inBackground, inTurn, orSay } from '@/lib/saves';
import type { Skill } from '@/lib/types';

/** Which nanos may use a skill. */
export default function SkillAccess({ skill }: { skill: Skill }) {
    const [problem, setProblem] = useState<string>();

    function save({ all_nanos, nano_ids }: Access) {
        const access = { all_nanos, nano_ids };

        setProblem(undefined);
        inTurn((done) =>
            router.patch(`/settings/skills/${skill.id}`, access, {
                ...inBackground,
                only: ['skill'],
                optimistic: (props) => ({
                    skill: { ...(props as unknown as { skill: Skill }).skill, ...access },
                }),
                ...orSay(setProblem),
                onError: () => setProblem(NOT_SAVED),
                onFinish: done,
            }),
        );
    }

    return (
        <section aria-labelledby="access" className="space-y-3">
            <h2 id="access" className="text-body-lg font-medium">
                Who may use it
            </h2>
            <p className="text-body-sm text-muted-foreground">
                Your nanos only use it for you. In a shared space, others can open the files it puts
                on a nano’s computer.
            </p>
            <NanoChoice access={skill} onChange={save} />
            <Problem text={problem} />
        </section>
    );
}
