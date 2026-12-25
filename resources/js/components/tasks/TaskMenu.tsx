import { EllipsisIcon, Trash2Icon } from 'lucide-react';

import { StatusSign } from '@/components/tasks/signs';
import { Button } from '@/components/ui/button';
import {
    DropdownMenu,
    DropdownMenuContent,
    DropdownMenuGroup,
    DropdownMenuItem,
    DropdownMenuLabel,
    DropdownMenuSeparator,
    DropdownMenuTrigger,
} from '@/components/ui/dropdown-menu';
import { reveal } from '@/lib/reveal';
import { STATUSES } from '@/lib/tasks';
import type { TaskCard, TaskStatus } from '@/lib/tasks';
import { cn } from '@/lib/utils';

/** What people do with a task without opening it. */
export interface TaskActions {
    onOpen: (task: TaskCard) => void;
    onMove: (task: TaskCard, status: TaskStatus) => void;
    onDelete: (task: TaskCard) => void;
}

interface Props {
    task: TaskCard;
    actions: TaskActions;
    className?: string;
}

/** Moves a task too, which works by touch and by keyboard. */
export default function TaskMenu({ task, actions, className }: Props) {
    const others = (Object.keys(STATUSES) as TaskStatus[]).filter(
        (status) => status !== task.status,
    );

    return (
        <DropdownMenu>
            <DropdownMenuTrigger
                render={
                    <Button
                        variant="ghost"
                        size="icon-xs"
                        aria-label={`More for ${reveal(task.title)}`}
                        className={cn('text-muted-foreground', className)}
                    />
                }
            >
                <EllipsisIcon className="size-4" />
            </DropdownMenuTrigger>
            <DropdownMenuContent align="end" className="w-44">
                <DropdownMenuItem onClick={() => actions.onOpen(task)}>Open</DropdownMenuItem>
                <DropdownMenuSeparator />
                <DropdownMenuGroup>
                    <DropdownMenuLabel>Move to</DropdownMenuLabel>
                    {others.map((status) => (
                        <DropdownMenuItem key={status} onClick={() => actions.onMove(task, status)}>
                            <StatusSign status={status} /> {STATUSES[status]}
                        </DropdownMenuItem>
                    ))}
                </DropdownMenuGroup>
                {task.may_delete && (
                    <>
                        <DropdownMenuSeparator />
                        <DropdownMenuItem
                            variant="destructive"
                            onClick={() => actions.onDelete(task)}
                        >
                            <Trash2Icon /> Delete
                        </DropdownMenuItem>
                    </>
                )}
            </DropdownMenuContent>
        </DropdownMenu>
    );
}
