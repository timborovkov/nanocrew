import { useState } from 'react';

import Choice from '@/components/Choice';
import Field from '@/components/Field';
import { Input } from '@/components/ui/input';
import { PRIORITIES, STATUSES } from '@/lib/tasks';
import type { TaskDetail, TaskEdit, TaskPriority, TaskStatus } from '@/lib/tasks';

interface Props {
    task: TaskDetail;
    doers: { value: string; label: string }[];
    onPick: (edit: TaskEdit) => void;
}

export default function TaskPicks({ task, doers, onPick }: Props) {
    return (
        <div className="grid grid-cols-2 gap-4">
            <Field label="Column">
                {(control) => (
                    <Choice
                        {...control}
                        value={task.status}
                        options={optionsOf<TaskStatus>(STATUSES)}
                        onChange={(status) => onPick({ status })}
                    />
                )}
            </Field>
            <Field
                label="Who does it"
                hint={
                    task.doer?.face
                        ? 'This only names a nano. To have it start, ask it in its chat.'
                        : undefined
                }
            >
                {(control) => (
                    <Choice
                        {...control}
                        value={task.doer?.key ?? ''}
                        options={[{ value: '', label: 'Nobody yet' }, ...doers]}
                        onChange={(doer) => onPick({ doer: doer || null })}
                    />
                )}
            </Field>
            <Field label="Priority">
                {(control) => (
                    <Choice
                        {...control}
                        value={task.priority}
                        options={optionsOf<TaskPriority>(PRIORITIES)}
                        onChange={(priority) => onPick({ priority })}
                    />
                )}
            </Field>
            <DueField
                // Someone else's new date replaces what's half typed...
                key={task.due_on}
                due={task.due_on ?? ''}
                onPick={(due) => onPick({ due_on: due || null })}
            />
        </div>
    );
}

function DueField({ due, onPick }: { due: string; onPick: (due: string) => void }) {
    const [value, setValue] = useState(due);

    return (
        <Field label="Due">
            {(control) => (
                <Input
                    {...control}
                    type="date"
                    value={value}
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
            )}
        </Field>
    );
}

function optionsOf<Code extends string>(names: Record<Code, string>) {
    return (Object.keys(names) as Code[]).map((value) => ({ value, label: names[value] }));
}
