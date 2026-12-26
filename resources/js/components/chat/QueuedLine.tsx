import {
    ArrowDownIcon,
    ArrowUpIcon,
    EllipsisIcon,
    PaperclipIcon,
    PencilIcon,
    SendIcon,
    Trash2Icon,
} from 'lucide-react';

import { useId } from 'react';
import type { PointerEvent } from 'react';

import { Button } from '@/components/ui/button';
import {
    DropdownMenu,
    DropdownMenuContent,
    DropdownMenuItem,
    DropdownMenuTrigger,
} from '@/components/ui/dropdown-menu';
import { deleteQueued, filesOf, moveQueued, sendQueued } from '@/lib/queue';
import { neighbour } from '@/lib/order';
import type { QueuedMessage } from '@/lib/types';
import { cn } from '@/lib/utils';

interface Props {
    message: QueuedMessage;
    messages: QueuedMessage[];
    isDragged: boolean;
    onGrab: (event: PointerEvent) => void;
    onEdit: () => void;
    onDeleted: () => void;
    onSent: () => void;
    onProblem: (problem: string | undefined) => void;
}

/** One queued message in a line, with what can be done with it. */
export default function QueuedLine({
    message,
    messages,
    isDragged,
    onGrab,
    onEdit,
    onDeleted,
    onSent,
    onProblem,
}: Props) {
    const { id, text } = message;
    const files = filesOf(message);
    const words = useId();
    const ids = messages.map((other) => other.id);
    const up = neighbour(ids, id, 'up');
    const down = neighbour(ids, id, 'down');

    return (
        <div
            className={cn(
                'group/line flex items-center gap-1 py-1 pr-1 pl-3 select-none [-webkit-touch-callout:none]',
                messages.length > 1 && 'cursor-grab',
                isDragged && 'opacity-50',
            )}
            onPointerDown={onGrab}
        >
            <div
                id={words}
                className="flex min-w-0 flex-1 flex-col sm:flex-row sm:items-center sm:gap-3"
            >
                {text && (
                    <p
                        dir="auto"
                        className="line-clamp-1 min-w-0 text-body wrap-anywhere pointer-coarse:line-clamp-2"
                    >
                        {text}
                    </p>
                )}
                {files && (
                    <p className="flex min-w-0 items-center gap-1 text-body-sm text-muted-foreground sm:max-w-56 sm:shrink-0">
                        <PaperclipIcon aria-hidden="true" className="size-3.5 shrink-0" />
                        <span className="truncate">{files}</span>
                    </p>
                )}
            </div>
            <Button
                variant="ghost"
                size="sm"
                aria-describedby={words}
                className="w-0 px-0 font-normal text-muted-foreground opacity-0 group-hover/line:w-auto group-hover/line:px-2.5 group-hover/line:opacity-100 focus-visible:w-auto focus-visible:px-2.5 focus-visible:opacity-100 pointer-coarse:hidden"
                onClick={() => sendQueued(id, onProblem, onSent)}
            >
                Send now
            </Button>
            <DropdownMenu>
                <DropdownMenuTrigger
                    render={
                        <Button
                            variant="ghost"
                            size="icon-sm"
                            data-more
                            aria-label="More for this message"
                            aria-describedby={words}
                            className="text-muted-foreground"
                        />
                    }
                >
                    <EllipsisIcon />
                </DropdownMenuTrigger>
                <DropdownMenuContent align="end">
                    <DropdownMenuItem
                        className="pointer-fine:hidden"
                        onClick={() => sendQueued(id, onProblem, onSent)}
                    >
                        <SendIcon /> Send now
                    </DropdownMenuItem>
                    <DropdownMenuItem onClick={onEdit}>
                        <PencilIcon /> Edit
                    </DropdownMenuItem>
                    {up !== undefined && (
                        <DropdownMenuItem onClick={() => moveQueued(id, up, onProblem)}>
                            <ArrowUpIcon /> Move up
                        </DropdownMenuItem>
                    )}
                    {down !== undefined && (
                        <DropdownMenuItem onClick={() => moveQueued(id, down, onProblem)}>
                            <ArrowDownIcon /> Move down
                        </DropdownMenuItem>
                    )}
                    <DropdownMenuItem
                        variant="destructive"
                        onClick={() => deleteQueued(id, onProblem, onDeleted)}
                    >
                        <Trash2Icon /> Delete
                    </DropdownMenuItem>
                </DropdownMenuContent>
            </DropdownMenu>
        </div>
    );
}
