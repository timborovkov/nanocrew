import { CommentCount, DoerName, DueDate, PriorityBadge } from '@/components/tasks/TaskFacts';
import TaskMenu from '@/components/tasks/TaskMenu';
import type { TaskActions } from '@/components/tasks/TaskMenu';
import { Button } from '@/components/ui/button';
import { reveal } from '@/lib/reveal';
import { STATUSES } from '@/lib/tasks';
import type { TaskCard, TaskColumn, TaskStatus } from '@/lib/tasks';
import { cn } from '@/lib/utils';

interface Props {
    columns: TaskColumn[];
    /** The one that shows where there's only room for one. */
    chosen: TaskStatus;
    actions: TaskActions;
    onChoose: (status: TaskStatus) => void;
    onMore: () => void;
}

/** Five columns, or one of them with buttons for the others where the screen is narrow. */
export default function TaskColumns({ columns, chosen, actions, onChoose, onMore }: Props) {
    return (
        <div className="@container space-y-3">
            <div
                role="group"
                aria-label="Column"
                className="flex gap-0.5 overflow-x-auto py-0.75 @3xl:hidden"
            >
                {columns.map(({ status, count }) => (
                    <Button
                        key={status}
                        id={`column-${status}`}
                        variant="ghost"
                        size="sm"
                        aria-pressed={status === chosen}
                        className="gap-1 px-1.5 text-muted-foreground aria-pressed:bg-accent aria-pressed:text-foreground"
                        onClick={() => onChoose(status)}
                    >
                        {STATUSES[status]} <span className="tabular-nums">{count}</span>
                    </Button>
                ))}
            </div>
            <div className="flex items-start gap-3 @3xl:overflow-x-auto @3xl:pb-2">
                {columns.map((column) => (
                    <Column
                        key={column.status}
                        column={column}
                        actions={actions}
                        isChosen={column.status === chosen}
                        onMore={onMore}
                    />
                ))}
            </div>
        </div>
    );
}

interface ColumnProps {
    column: TaskColumn;
    actions: TaskActions;
    isChosen: boolean;
    onMore: () => void;
}

function Column({ column: { status, count, tasks }, actions, isChosen, onMore }: ColumnProps) {
    return (
        <section
            aria-labelledby={`heading-${status}`}
            className={cn(
                'min-w-0 flex-1 space-y-2 @3xl:block @3xl:min-w-44 @3xl:rounded-xl @3xl:border @3xl:bg-card @3xl:p-2',
                !isChosen && 'hidden',
            )}
        >
            <h2
                id={`heading-${status}`}
                className="flex items-center gap-2 px-1 text-body-sm font-medium @max-3xl:sr-only"
            >
                {STATUSES[status]}
                <span className="text-muted-foreground tabular-nums">{count}</span>
            </h2>
            {tasks.length === 0 ? (
                <p className="px-1 py-2 text-body-sm text-muted-foreground">Nothing here.</p>
            ) : (
                <ul className="space-y-2">
                    {tasks.map((task) => (
                        <Card key={task.id} task={task} actions={actions} />
                    ))}
                </ul>
            )}
            {count > tasks.length && (
                <Button variant="ghost" size="sm" className="w-full" onClick={onMore}>
                    {tasks.length} of {count}. Show more
                </Button>
            )}
        </section>
    );
}

function Card({ task, actions }: { task: TaskCard; actions: TaskActions }) {
    return (
        <li className="relative rounded-lg border bg-background">
            <button
                type="button"
                id={`task-${task.id}`}
                className="flex w-full flex-col gap-1.5 rounded-lg p-3 text-left text-body outline-none hover:bg-muted/50 focus-visible:ring-3 focus-visible:ring-ring/50"
                onClick={() => actions.onOpen(task)}
            >
                <span dir="auto" className="w-full pr-7 font-medium wrap-anywhere">
                    {reveal(task.title)}
                </span>
                <span className="flex w-full flex-wrap items-center gap-x-2.5 gap-y-1 text-label text-muted-foreground">
                    <span className="tabular-nums">#{task.number}</span>
                    {task.priority !== 'normal' && <PriorityBadge priority={task.priority} />}
                    <DueDate task={task} />
                    <CommentCount count={task.comments} />
                    {task.doer && <DoerName doer={task.doer} className="max-w-full" />}
                </span>
            </button>
            <div className="absolute top-1.5 right-1.5">
                <TaskMenu task={task} actions={actions} />
            </div>
        </li>
    );
}
