import { Button } from '@/components/ui/button';
import { reveal } from '@/lib/reveal';
import type { DeletedTask } from '@/lib/tasks';
import { shortTime } from '@/lib/time';

interface Props {
    tasks: DeletedTask[];
    onRestore: (task: DeletedTask) => void;
}

export default function DeletedTasks({ tasks, onRestore }: Props) {
    return (
        <section aria-labelledby="deleted" className="max-w-3xl space-y-3">
            <h2 id="deleted" className="text-heading3 font-medium">
                Deleted tasks
            </h2>
            <p className="text-body text-muted-foreground">
                {tasks.length === 0
                    ? 'Nothing was deleted in the last 30 days.'
                    : 'Everyone here can bring these back, for 30 days after they were deleted.'}
            </p>
            {tasks.length > 0 && (
                <ul className="-mx-3">
                    {tasks.map((task) => (
                        <li
                            key={task.id}
                            className="flex items-center gap-3 rounded-lg px-3 py-2 text-body hover:bg-card dark:hover:bg-muted"
                        >
                            <span className="shrink-0 text-label text-muted-foreground tabular-nums">
                                #{task.number}
                            </span>
                            <span dir="auto" className="min-w-0 flex-1 truncate">
                                {reveal(task.title)}
                            </span>
                            <time
                                dateTime={task.deleted_at}
                                className="text-label text-muted-foreground"
                            >
                                {shortTime(task.deleted_at)}
                            </time>
                            <Button
                                variant="secondary"
                                size="sm"
                                aria-label={`Restore ${reveal(task.title)}`}
                                onClick={() => onRestore(task)}
                            >
                                Restore
                            </Button>
                        </li>
                    ))}
                </ul>
            )}
        </section>
    );
}
