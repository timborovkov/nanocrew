import { memo } from 'react';
import type { PointerEvent, ReactNode } from 'react';

import { Face, PrioritySign } from '@/components/tasks/signs';
import { CommentCount, DueDate } from '@/components/tasks/TaskFacts';
import TaskMenu from '@/components/tasks/TaskMenu';
import type { TaskActions } from '@/components/tasks/TaskMenu';
import { reveal } from '@/lib/reveal';
import { isOpen, PRIORITIES } from '@/lib/tasks';
import type { TaskCard } from '@/lib/tasks';
import { cn } from '@/lib/utils';

export const SURFACE = 'rounded-lg bg-card text-body dark:bg-muted';

interface Props {
    task: TaskCard;
    actions: TaskActions;
    /** Whether it's in someone's hand, so only its shadow is left here. */
    isHeld: boolean;
    onGrab: (event: PointerEvent<HTMLElement>, task: TaskCard) => void;
}

export default memo(function BoardCard({ task, actions, isHeld, onGrab }: Props) {
    return (
        <li className={cn('group/card relative', isHeld && 'opacity-35')}>
            <button
                type="button"
                id={`task-${task.id}`}
                title={`#${task.number}`}
                className={cn(
                    SURFACE,
                    'w-full text-left transition-colors outline-none select-none [-webkit-touch-callout:none] hover:bg-accent focus-visible:ring-3 focus-visible:ring-ring/50 dark:hover:bg-accent',
                )}
                onPointerDown={(event) => onGrab(event, task)}
                onClick={() => actions.onOpen(task)}
            >
                <CardFace task={task} />
            </button>
            <TaskMenu
                task={task}
                actions={actions}
                className="absolute -top-2.5 right-1.5 bg-popover opacity-0 shadow-sm ring-1 ring-border group-hover/card:opacity-100 focus-visible:opacity-100 aria-expanded:opacity-100 pointer-coarse:top-1.5 pointer-coarse:bg-transparent pointer-coarse:opacity-100 pointer-coarse:shadow-none pointer-coarse:ring-0"
            />
        </li>
    );
});

/** What a card says, wherever it is. */
export function CardFace({ task }: { task: TaskCard }) {
    const isDone = !isOpen(task.status);
    const hasPriority = task.priority !== 'normal' && !isDone;
    const hasFacts = hasPriority || task.due_on !== null || task.comments > 0;
    const doer = task.doer && (
        <span title={reveal(task.doer.name)} className="ml-auto shrink-0">
            <Face {...task.doer} />
            <span className="sr-only">{reveal(task.doer.name)}</span>
        </span>
    );

    return (
        <span className="flex flex-col gap-2.5 p-3">
            <span className="flex items-end gap-2 pointer-coarse:pr-7">
                <span
                    dir="auto"
                    className={cn(
                        'line-clamp-2 min-w-0 flex-1 wrap-anywhere',
                        isDone && 'text-muted-foreground',
                    )}
                >
                    {reveal(task.title)}
                </span>
                {!hasFacts && doer}
            </span>
            {hasFacts && (
                <Facts>
                    {hasPriority && (
                        // Without room for the word it wraps out of sight, and the sign stays...
                        <span className="flex h-5 min-w-3.5 flex-wrap content-start gap-x-1.5 overflow-hidden">
                            <PrioritySign priority={task.priority} className="my-0.75" />
                            <span
                                className={cn('leading-5', task.priority !== 'urgent' && 'sr-only')}
                            >
                                {PRIORITIES[task.priority]}
                            </span>
                        </span>
                    )}
                    <DueDate task={task} />
                    <CommentCount count={task.comments} />
                    {doer}
                </Facts>
            )}
        </span>
    );
}

function Facts({ children }: { children: ReactNode }) {
    return (
        <span className="flex h-5 items-center gap-3 text-label text-muted-foreground">
            {children}
        </span>
    );
}
