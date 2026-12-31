import { Link } from '@inertiajs/react';
import { FolderGit2Icon } from 'lucide-react';

import { WORKPLACES_PATH } from '@/lib/coding';
import { reveal } from '@/lib/reveal';

interface Props {
    workplace: string;
    repository: string;
}

/** The code workplace that an agent is in. It leads to all of them. */
export default function WorkplaceLink({ workplace, repository }: Props) {
    return (
        <Link
            href={WORKPLACES_PATH}
            aria-label={`Code workplace ${reveal(workplace)}, ${reveal(repository)}`}
            className="group/workplace flex min-w-0 items-center gap-2 rounded-md text-body-sm outline-none focus-visible:ring-2 focus-visible:ring-ring pointer-coarse:min-h-10"
        >
            <FolderGit2Icon aria-hidden="true" className="size-4 shrink-0 text-muted-foreground" />
            <span className="max-w-3/5 shrink-0 truncate font-medium underline-offset-2 group-hover/workplace:underline">
                {reveal(workplace)}
            </span>
            <span className="min-w-0 truncate text-muted-foreground">{reveal(repository)}</span>
        </Link>
    );
}
