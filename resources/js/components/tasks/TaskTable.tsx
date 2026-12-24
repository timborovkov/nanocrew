import { CommentCount, DoerName, DueDate, PriorityBadge } from '@/components/tasks/TaskFacts';
import TaskMenu from '@/components/tasks/TaskMenu';
import type { TaskActions } from '@/components/tasks/TaskMenu';
import { Button } from '@/components/ui/button';
import { reveal } from '@/lib/reveal';
import { STATUSES } from '@/lib/tasks';
import type { TaskCard, TaskColumn } from '@/lib/tasks';

interface Props {
    columns: TaskColumn[];
    actions: TaskActions;
    onMore: () => void;
}

/** The same tasks in rows, or on a phone in one block each. */
export default function TaskTable({ columns, actions, onMore }: Props) {
    const tasks = columns.flatMap((column) => column.tasks);
    const count = columns.reduce((sum, column) => sum + column.count, 0);

    return (
        <div className="space-y-3">
            <div className="overflow-x-auto rounded-xl border">
                <table aria-label="Tasks" className="w-full border-collapse text-body max-sm:block">
                    <thead className="max-sm:sr-only">
                        <tr className="border-b text-left text-body-sm text-muted-foreground *:px-3 *:py-2 *:font-medium">
                            <th scope="col">Task</th>
                            <th scope="col">Column</th>
                            <th scope="col">Who</th>
                            <th scope="col">Priority</th>
                            <th scope="col">Due</th>
                            <th scope="col">
                                <span className="sr-only">More</span>
                            </th>
                        </tr>
                    </thead>
                    <tbody className="max-sm:block">
                        {tasks.map((task) => (
                            <Row key={task.id} task={task} actions={actions} />
                        ))}
                    </tbody>
                </table>
            </div>
            {count > tasks.length && (
                <div className="flex items-center gap-3 text-body-sm text-muted-foreground">
                    <p>
                        {tasks.length} of {count}
                    </p>
                    <Button variant="secondary" size="sm" onClick={onMore}>
                        Show more
                    </Button>
                </div>
            )}
        </div>
    );
}

function Row({ task, actions }: { task: TaskCard; actions: TaskActions }) {
    return (
        <tr className="border-b last:border-0 max-sm:relative max-sm:flex max-sm:flex-wrap max-sm:items-center max-sm:gap-x-3 max-sm:gap-y-1 max-sm:p-3 max-sm:pr-12 sm:*:px-3 sm:*:py-1.5">
            <td className="max-sm:w-full sm:w-full">
                <button
                    type="button"
                    id={`task-${task.id}`}
                    className="flex min-h-6 w-full items-baseline gap-2 rounded-md text-left outline-none hover:underline focus-visible:ring-3 focus-visible:ring-ring/50 pointer-coarse:min-h-10 pointer-coarse:items-center"
                    onClick={() => actions.onOpen(task)}
                >
                    <span className="shrink-0 text-label text-muted-foreground tabular-nums">
                        #{task.number}
                    </span>
                    <span dir="auto" className="min-w-0 font-medium wrap-anywhere">
                        {reveal(task.title)}
                    </span>
                    <span className="shrink-0 text-label text-muted-foreground">
                        <CommentCount count={task.comments} />
                    </span>
                </button>
            </td>
            <td className="whitespace-nowrap text-muted-foreground">{STATUSES[task.status]}</td>
            <td className="max-w-48 text-muted-foreground empty:hidden sm:empty:table-cell">
                {task.doer && <DoerName doer={task.doer} />}
            </td>
            <td className={task.priority === 'normal' ? 'max-sm:hidden' : undefined}>
                <PriorityBadge priority={task.priority} />
            </td>
            <td className="whitespace-nowrap text-body-sm text-muted-foreground empty:hidden sm:empty:table-cell">
                <DueDate task={task} />
            </td>
            <td className="max-sm:absolute max-sm:top-1.5 max-sm:right-1.5">
                <TaskMenu task={task} actions={actions} />
            </td>
        </tr>
    );
}
