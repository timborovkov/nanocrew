import { router } from '@inertiajs/react';

import { Switch } from '@/components/ui/switch';
import { NOT_SAVED, inBackground, inTurn, orSay } from '@/lib/saves';
import type { Skill } from '@/lib/types';

interface Props {
    skill: Skill;
    /** The prop to read again. */
    only: 'skill' | 'skills';
    onProblem: (problem: string | undefined) => void;
}

/** Turns a skill on or off, right away. */
export default function SkillSwitch({ skill, only, onProblem }: Props) {
    function turn(active: boolean) {
        onProblem(undefined);
        inTurn((done) =>
            router.patch(
                `/settings/skills/${skill.id}`,
                { active },
                {
                    ...inBackground,
                    only: [only],
                    optimistic: (props) =>
                        only === 'skill'
                            ? { skill: { ...(props.skill as Skill), active } }
                            : {
                                  skills: (props.skills as Skill[]).map((one) =>
                                      one.id === skill.id ? { ...one, active } : one,
                                  ),
                              },
                    ...orSay(onProblem),
                    onError: () => onProblem(NOT_SAVED),
                    onFinish: done,
                },
            ),
        );
    }

    return (
        <Switch aria-label={`${skill.name} is on`} checked={skill.active} onCheckedChange={turn} />
    );
}
