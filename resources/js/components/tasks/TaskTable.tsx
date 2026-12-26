import { memo, useState } from 'react';

import { Face, PrioritySign, StatusSign } from '@/components/tasks/signs';
import { CommentCount, DueDate } from '@/components/tasks/TaskFacts';
import TaskMenu from '@/components/tasks/TaskMenu';
import type { TaskActions } from '@/components/tasks/TaskMenu';
import { Button } from '@/components/ui/button';
import { reveal } from '@/lib/reveal';
import { isOpen, LATEST, PRIORITIES, STATUSES } from '@/lib/tasks';
import type { TaskCard, TaskColumn } from '@/lib/tasks';
import { cn } from '@/lib/utils';

interface Props {
    columns: TaskColumn[];
    actions: TaskActions;
    onMore: () => void;
}

/** The same tasks in rows, one column of the board below the other. */
export default function TaskTable({ columns, actions, onMore }: Props) {
    return (
        <table aria-label="Tasks" className="block text-body @3xl:table @3xl:w-full">
            <thead className="sr-only">
                <tr>
                    <th scope="col">Task</th>
                    <th scope="col">Priority</th>
                    <th scope="col">Due</th>
                    <th scope="col">Who</th>
                    <th scope="col">More</th>
                </tr>
            </thead>
            {columns
                .filter(({ count }) => count > 0)
                .map((column) => (
                    <Group key={column.status} column={column} actions={actions} onMore={onMore} />
                ))}
        </table>
    );
}

interface GroupProps extends Omit<Props, 'columns'> {
    column: TaskColumn;
}

function Group({ column: { status, count, tasks }, actions, onMore }: GroupProps) {
    const [isWhole, setWhole] = useState(() => isOpen(status));
    const shown = isWhole ? tasks : tasks.slice(0, LATEST);

    return (
        <tbody className="block @3xl:table-row-group">
            <tr className="block @3xl:table-row">
                <th
                    scope="rowgroup"
                    colSpan={5}
                    className="block px-3 pt-5 pb-1.5 text-left font-medium @3xl:table-cell"
                >
                    <span className="flex items-center gap-2">
                        <StatusSign status={status} />
                        {STATUSES[status]}
                        <span className="font-normal text-muted-foreground tabular-nums">
                            {count}
                        </span>
                    </span>
                </th>
            </tr>
            {shown.map((task) => (
                <Row key={task.id} task={task} actions={actions} />
            ))}
            {count > shown.length && (
                <tr className="block @3xl:table-row">
                    <td colSpan={5} className="block @3xl:table-cell">
                        <Button
                            variant="ghost"
                            className="px-3 font-normal text-muted-foreground @3xl:pl-9"
                            onClick={isWhole ? onMore : () => setWhole(true)}
                        >
                            {(count - shown.length).toLocaleString()} more
                        </Button>
                    </td>
                </tr>
            )}
        </tbody>
    );
}

const CELL =
    'whitespace-nowrap text-body-sm text-muted-foreground empty:hidden @3xl:px-3 @3xl:empty:table-cell';

const Row = memo(function Row({ task, actions }: { task: TaskCard; actions: TaskActions }) {
    const hasPriority = task.priority !== 'normal' && isOpen(task.status);

    return (
        <tr className="group/row relative flex flex-wrap items-center gap-x-3 gap-y-1 py-2.5 pr-12 pl-3 hover:bg-card @3xl:table-row dark:hover:bg-muted [&>td:first-child]:rounded-l-lg [&>td:last-child]:rounded-r-lg">
            <td className="w-full @3xl:py-2.5 @3xl:pr-3 @3xl:pl-9">
                <button
                    type="button"
                    id={`task-${task.id}`}
                    title={`#${task.number}`}
                    // The whole row opens it...
                    className="flex w-full items-center gap-3 rounded-md text-left outline-none after:absolute after:inset-0 after:rounded-lg focus-visible:after:ring-3 focus-visible:after:ring-ring/50"
                    onClick={() => actions.onOpen(task)}
                >
                    <span
                        dir="auto"
                        className={cn(
                            'min-w-0 wrap-anywhere',
                            !isOpen(task.status) && 'text-muted-foreground',
                        )}
                    >
                        {reveal(task.title)}
                    </span>
                    <span className="shrink-0 text-label text-muted-foreground">
                        <CommentCount count={task.comments} />
                    </span>
                </button>
            </td>
            <td className={CELL}>
                {hasPriority && (
                    <span className="flex items-center gap-1.5">
                        <PrioritySign priority={task.priority} /> {PRIORITIES[task.priority]}
                    </span>
                )}
            </td>
            <td className={CELL}>
                <DueDate task={task} />
            </td>
            <td className={CELL}>
                {task.doer && (
                    <span className="flex max-w-40 items-center gap-2">
                        <Face {...task.doer} className="size-4.5" />
                        <span className="truncate">{reveal(task.doer.name)}</span>
                    </span>
                )}
            </td>
            <td className="absolute top-1.5 right-1.5 z-10 @3xl:static @3xl:pr-2">
                <TaskMenu
                    task={task}
                    actions={actions}
                    className="relative z-10 opacity-0 group-hover/row:opacity-100 focus-visible:opacity-100 aria-expanded:opacity-100 pointer-coarse:opacity-100"
                />
            </td>
        </tr>
    );
});
