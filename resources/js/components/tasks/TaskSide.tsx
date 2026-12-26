import { CalendarIcon } from 'lucide-react';
import { useState } from 'react';
import type { ReactNode } from 'react';

import { Face, PrioritySign, StatusSign } from '@/components/tasks/signs';
import {
    Select,
    SelectContent,
    SelectItem,
    SelectTrigger,
    SelectValue,
} from '@/components/ui/select';
import { dueOf, PRIORITIES, STATUSES } from '@/lib/tasks';
import type { DoerOption, TaskDetail, TaskEdit, TaskPriority, TaskStatus } from '@/lib/tasks';
import { cn } from '@/lib/utils';

interface Props {
    task: TaskDetail;
    doers: DoerOption[];
    onPick: (edit: TaskEdit) => void;
}

/** The facts of a task, each a quiet row that opens when it's clicked. */
export default function TaskSide({ task, doers, onPick }: Props) {
    const people = [{ value: '', label: 'Nobody yet', name: '', face: null }, ...doers];

    return (
        <div>
            <dl className="-mx-2 grid grid-cols-2 gap-x-2 md:mx-0 md:grid-cols-1 md:gap-0.5">
                <Fact label="Column">
                    <Pick
                        label="Column"
                        value={task.status}
                        options={(Object.keys(STATUSES) as TaskStatus[]).map((status) => ({
                            value: status,
                            label: STATUSES[status],
                            sign: <StatusSign status={status} />,
                        }))}
                        onPick={(status) => onPick({ status })}
                    />
                </Fact>
                <Fact label="Who">
                    <Pick
                        label="Who does it"
                        value={task.doer?.key ?? ''}
                        options={people.map(({ value, label, name, face }) => ({
                            value,
                            label,
                            sign: value ? (
                                <Face name={name} face={face} className="size-4.5" />
                            ) : null,
                        }))}
                        onPick={(doer) => onPick({ doer: doer || null })}
                    />
                </Fact>
                <Fact label="Priority">
                    <Pick
                        label="Priority"
                        value={task.priority}
                        options={(Object.keys(PRIORITIES) as TaskPriority[]).map((priority) => ({
                            value: priority,
                            label: PRIORITIES[priority],
                            sign: <PrioritySign priority={priority} />,
                        }))}
                        onPick={(priority) => onPick({ priority })}
                    />
                </Fact>
                <Fact label="Due">
                    <DueInput
                        // Someone else's new date replaces what's half typed...
                        key={task.due_on}
                        due={task.due_on ?? ''}
                        label={dueOf(task)?.label}
                        isLate={dueOf(task)?.late ?? false}
                        onPick={(due) => onPick({ due_on: due || null })}
                    />
                </Fact>
            </dl>
            {task.doer?.face && (
                <p className="mt-3 text-body-sm text-muted-foreground">
                    This only names a nano. To have it start, ask it in its chat.
                </p>
            )}
        </div>
    );
}

function Fact({ label, children }: { label: string; children: ReactNode }) {
    return (
        <div className="flex min-w-0 items-center">
            <dt className="w-16 shrink-0 text-body-sm text-muted-foreground max-md:sr-only">
                {label}
            </dt>
            <dd className="min-w-0 flex-1">{children}</dd>
        </div>
    );
}

const QUIET =
    'w-full rounded-md max-md:px-2 border-transparent bg-transparent hover:bg-muted dark:bg-transparent dark:hover:bg-accent';

interface PickProps<Value> {
    label: string;
    value: Value;
    options: { value: Value; label: string; sign: ReactNode }[];
    onPick: (value: Value) => void;
}

function Pick<Value extends string>({ label, value, options, onPick }: PickProps<Value>) {
    return (
        <Select
            items={options}
            value={value}
            onValueChange={(next: Value | null) => next !== null && onPick(next)}
        >
            <SelectTrigger
                aria-label={label}
                className={cn(
                    QUIET,
                    'md:[&>svg]:opacity-0 md:hover:[&>svg]:opacity-100 max-md:[&>svg]:hidden',
                )}
            >
                <SelectValue>
                    {(now: Value) => {
                        const option = options.find((one) => one.value === now);

                        return (
                            <>
                                {option?.sign}
                                <span className={cn('truncate', !now && 'text-muted-foreground')}>
                                    {option?.label}
                                </span>
                            </>
                        );
                    }}
                </SelectValue>
            </SelectTrigger>
            <SelectContent>
                {options.map((option) => (
                    <SelectItem key={option.value} value={option.value}>
                        <span className="flex items-center gap-2">
                            {option.sign}
                            {option.label}
                        </span>
                    </SelectItem>
                ))}
            </SelectContent>
        </Select>
    );
}

interface DueInputProps {
    due: string;
    label: string | undefined;
    isLate: boolean;
    onPick: (due: string) => void;
}

function DueInput({ due, label, isLate, onPick }: DueInputProps) {
    const [value, setValue] = useState(due);

    return (
        <div
            className={cn(
                QUIET,
                'group/due relative flex h-8 items-center gap-1.5 border px-2.5 text-body focus-within:border-ring has-focus-visible:ring-3 has-focus-visible:ring-ring/50 pointer-coarse:min-h-10',
            )}
        >
            <CalendarIcon
                aria-hidden="true"
                className="size-3.5 text-muted-foreground group-focus-within/due:hidden"
            />
            <span
                aria-hidden="true"
                className={cn(
                    'truncate group-focus-within/due:hidden',
                    !due && 'text-muted-foreground',
                    isLate && 'text-destructive',
                )}
            >
                {label ?? 'No date'}
            </span>
            <input
                type="date"
                aria-label="Due"
                className="absolute inset-0 w-full cursor-pointer rounded-md px-2.5 opacity-0 outline-none focus:static focus:p-0 focus:opacity-100"
                value={value}
                onClick={(event) => event.currentTarget.showPicker()}
                onChange={(event) => {
                    const next = event.target.value;
                    setValue(next);

                    // While someone types a year, it goes through 0002 and 0202...
                    if (next >= '2000' && next !== due) {
                        onPick(next);
                    }
                }}
                // It's empty as long as part of it is, so only then it's known to be meant...
                onBlur={(event) => {
                    if (!event.target.value && !event.target.validity.badInput && due) {
                        onPick('');
                    }
                }}
            />
        </div>
    );
}
