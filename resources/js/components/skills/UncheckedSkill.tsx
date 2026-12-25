import { useForm } from '@inertiajs/react';

import Problem from '@/components/Problem';
import SkillText from '@/components/skills/SkillText';
import { Button } from '@/components/ui/button';
import { ifOffline } from '@/lib/saves';
import type { SkillContents } from '@/lib/types';

interface Props {
    id: number;
    contents: SkillContents;
    fingerprint: string;
}

/** What may be a stranger's idea, for its owner to read and vouch for. */
export default function UncheckedSkill({ id, contents, fingerprint }: Props) {
    const { post, processing, errors, setError } = useForm({ seen: fingerprint });

    return (
        <section aria-label="Not checked" className="space-y-4 rounded-xl bg-muted p-4">
            <p className="text-body">
                Nobody checked this. It came with an import, or a nano wrote it after reading
                something from outside, such as a web page. Read it, then keep it, change it below,
                or delete it.
            </p>
            <SkillText contents={contents} />
            <Problem text={errors.seen} />
            <Button
                disabled={processing}
                onClick={() =>
                    post(`/settings/skills/${id}/vouch`, {
                        preserveScroll: true,
                        preserveState: true,
                        ...ifOffline((reason) => setError('seen', reason)),
                    })
                }
            >
                Looks right
            </Button>
        </section>
    );
}
