import { CalendarIcon, MessageSquareIcon } from 'lucide-react';

import { dueOf } from '@/lib/tasks';
import type { TaskCard } from '@/lib/tasks';
import { cn } from '@/lib/utils';

export function DueDate({ task }: { task: TaskCard }) {
    const due = dueOf(task);

    return (
        due && (
            <span
                className={cn(
                    'flex shrink-0 items-center gap-1 whitespace-nowrap',
                    due.late && 'text-destructive',
                )}
            >
                <CalendarIcon aria-hidden="true" className="size-3.5 shrink-0" />
                <span className="sr-only">{due.late ? 'Overdue, was due' : 'Due'}</span>
                <time dateTime={task.due_on ?? undefined}>{due.label}</time>
            </span>
        )
    );
}

export function CommentCount({ count }: { count: number }) {
    return (
        count > 0 && (
            <span className="flex shrink-0 items-center gap-1 tabular-nums">
                <MessageSquareIcon aria-hidden="true" className="size-3.5 shrink-0" />
                {count}
                <span className="sr-only">{count === 1 ? 'comment' : 'comments'}</span>
            </span>
        )
    );
}
