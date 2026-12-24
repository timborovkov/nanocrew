import { ArrowRightIcon, EllipsisIcon, PanelRightOpenIcon, Trash2Icon } from 'lucide-react';

import { Button } from '@/components/ui/button';
import {
    DropdownMenu,
    DropdownMenuContent,
    DropdownMenuItem,
    DropdownMenuTrigger,
} from '@/components/ui/dropdown-menu';
import { reveal } from '@/lib/reveal';
import { STATUSES } from '@/lib/tasks';
import type { TaskCard, TaskStatus } from '@/lib/tasks';

/** What people do with a task without opening it. */
export interface TaskActions {
    onOpen: (task: TaskCard) => void;
    onMove: (task: TaskCard, status: TaskStatus) => void;
    onDelete: (task: TaskCard) => void;
}

/** Moves a task too, which works by touch and by keyboard. */
export default function TaskMenu({ task, actions }: { task: TaskCard; actions: TaskActions }) {
    const others = (Object.keys(STATUSES) as TaskStatus[]).filter(
        (status) => status !== task.status,
    );

    return (
        <DropdownMenu>
            <DropdownMenuTrigger
                render={
                    <Button
                        variant="ghost"
                        size="icon-sm"
                        aria-label={`More for ${reveal(task.title)}`}
                        className="text-muted-foreground"
                    />
                }
            >
                <EllipsisIcon />
            </DropdownMenuTrigger>
            <DropdownMenuContent align="end" className="w-48">
                <DropdownMenuItem onClick={() => actions.onOpen(task)}>
                    <PanelRightOpenIcon /> Open
                </DropdownMenuItem>
                {others.map((status) => (
                    <DropdownMenuItem key={status} onClick={() => actions.onMove(task, status)}>
                        <ArrowRightIcon /> Move to {STATUSES[status]}
                    </DropdownMenuItem>
                ))}
                {task.may_delete && (
                    <DropdownMenuItem variant="destructive" onClick={() => actions.onDelete(task)}>
                        <Trash2Icon /> Delete
                    </DropdownMenuItem>
                )}
            </DropdownMenuContent>
        </DropdownMenu>
    );
}
