import {
    CheckIcon,
    GitMergeIcon,
    GitPullRequestClosedIcon,
    GitPullRequestDraftIcon,
    GitPullRequestIcon,
    TriangleAlertIcon,
    XIcon,
} from 'lucide-react';

import { Spinner } from '@/components/ui/spinner';
import { stageOf } from '@/lib/pulls';
import type { Stage } from '@/lib/pulls';
import type { PullRequest } from '@/lib/types';
import { cn } from '@/lib/utils';

const TONES: Record<Stage['tone'], string> = {
    plain: 'text-muted-foreground',
    busy: 'text-muted-foreground',
    good: 'text-status-working',
    done: 'text-status-review',
    warning: 'text-warning',
    bad: 'text-destructive',
};

/** How a pull request stands. */
export default function PullStage({ pull }: { pull: PullRequest }) {
    const stage = stageOf(pull);

    if (!stage) {
        return null;
    }

    return (
        <p role="status" className="flex flex-wrap items-center gap-x-2.5 text-body-sm">
            <span className={cn('flex items-center gap-1.5 font-medium', TONES[stage.tone])}>
                <Sign tone={stage.tone} state={pull.state} />
                {stage.name}
            </span>
            {stage.note && <span className="text-muted-foreground">{stage.note}</span>}
        </p>
    );
}

type SignProps = Pick<Stage, 'tone'> & Pick<PullRequest, 'state'>;

function Sign({ tone, state }: SignProps) {
    const look = { 'aria-hidden': true, className: 'size-4' };

    switch (tone) {
        case 'busy':
            return <Spinner {...look} />;
        case 'good':
            return <CheckIcon {...look} />;
        case 'bad':
            return <XIcon {...look} />;
        case 'warning':
            return <TriangleAlertIcon {...look} />;
        case 'done':
            return <GitMergeIcon {...look} />;
        case 'plain':
    }

    switch (state) {
        case 'closed':
            return <GitPullRequestClosedIcon {...look} />;
        case 'draft':
            return <GitPullRequestDraftIcon {...look} />;
        default:
            return <GitPullRequestIcon {...look} />;
    }
}
