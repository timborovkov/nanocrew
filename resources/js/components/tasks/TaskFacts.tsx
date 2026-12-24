import { CalendarIcon, MessageSquareIcon } from 'lucide-react';

import Glyph from '@/components/Glyph';
import { Badge } from '@/components/ui/badge';
import { reveal } from '@/lib/reveal';
import { dueOf, PRIORITIES } from '@/lib/tasks';
import type { Doer, TaskCard, TaskPriority } from '@/lib/tasks';
import { cn } from '@/lib/utils';

export function DoerName({ doer, className }: { doer: Doer; className?: string }) {
    return (
        <span className={cn('flex min-w-0 items-center gap-1.5', className)}>
            {doer.face && (
                <Glyph seed={doer.face.glyph} color={doer.face.color} className="size-4" />
            )}
            <span className="truncate">{reveal(doer.name)}</span>
        </span>
    );
}

export function PriorityBadge({ priority }: { priority: TaskPriority }) {
    return (
        <Badge variant={priority === 'urgent' ? 'destructive' : 'secondary'}>
            {PRIORITIES[priority]}
        </Badge>
    );
}

export function DueDate({ task }: { task: TaskCard }) {
    const due = dueOf(task);

    return (
        due && (
            <span className={cn('flex items-center gap-1', due.late && 'text-destructive')}>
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
            <span className="flex items-center gap-1 tabular-nums">
                <MessageSquareIcon aria-hidden="true" className="size-3.5 shrink-0" />
                {count}
                <span className="sr-only">{count === 1 ? 'comment' : 'comments'}</span>
            </span>
        )
    );
}
