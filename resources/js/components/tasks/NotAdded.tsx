import { Button } from '@/components/ui/button';
import type { NewTask } from '@/lib/new-tasks';
import { reveal } from '@/lib/reveal';

interface Props {
    tasks: NewTask[];
    onRetry: () => void;
    onDiscard: () => void;
}

/** What someone added that didn't get to the server. */
export default function NotAdded({ tasks, onRetry, onDiscard }: Props) {
    const last = tasks.at(-1);

    return (
        last && (
            <div className="mx-3 mt-3 flex flex-wrap items-center gap-x-4 gap-y-2 rounded-lg bg-card px-3 py-2.5 text-body dark:bg-muted">
                <div role="alert" className="min-w-0 flex-1 basis-64">
                    <p className="font-medium">
                        {tasks.length === 1
                            ? 'Not added yet'
                            : `${tasks.length} tasks not added yet`}
                    </p>
                    <ul className="max-h-32 list-inside list-disc overflow-y-auto">
                        {tasks.map(({ key, title }) => (
                            <li key={key} dir="auto" className="wrap-anywhere">
                                {reveal(title)}
                            </li>
                        ))}
                    </ul>
                    <p className="text-body-sm text-muted-foreground">{last.problem}</p>
                </div>
                <div className="flex gap-2">
                    <Button size="sm" onClick={onRetry}>
                        Try again
                    </Button>
                    <Button variant="ghost" size="sm" onClick={onDiscard}>
                        Discard
                    </Button>
                </div>
            </div>
        )
    );
}
