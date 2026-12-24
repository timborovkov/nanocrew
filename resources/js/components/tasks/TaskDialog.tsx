import { useState } from 'react';
import type { FormEvent } from 'react';

import Field from '@/components/Field';
import Problem from '@/components/Problem';
import TaskEntries from '@/components/tasks/TaskEntries';
import TaskPicks from '@/components/tasks/TaskPicks';
import {
    AlertDialog,
    AlertDialogAction,
    AlertDialogCancel,
    AlertDialogContent,
    AlertDialogDescription,
    AlertDialogFooter,
    AlertDialogHeader,
    AlertDialogTitle,
} from '@/components/ui/alert-dialog';
import { Button } from '@/components/ui/button';
import { Dialog, DialogContent, DialogHeader, DialogTitle } from '@/components/ui/dialog';
import { Input } from '@/components/ui/input';
import { Textarea } from '@/components/ui/textarea';
import { reveal } from '@/lib/reveal';
import { clashes, isChanged, typed } from '@/lib/tasks';
import type { TaskCard, TaskDetail, TextDraft } from '@/lib/tasks';
import type { TaskSaves } from '@/lib/use-task-saves';

interface Props {
    task: TaskDetail;
    doers: { value: string; label: string }[];
    saves: TaskSaves;
    onDelete: (task: TaskCard) => void;
    onClose: () => void;
}

/** Everything about one task. What's picked saves at once, and text once they say so. */
export default function TaskDialog({ task, doers, saves, onDelete, onClose }: Props) {
    const [title, setTitle] = useState<TextDraft>();
    const [description, setDescription] = useState<TextDraft>();
    const [comment, setComment] = useState('');
    const [isLeaving, setLeaving] = useState(false);
    const changed = {
        ...(isChanged(title, task.title) && { title: title.value }),
        ...(isChanged(description, task.description) && { description: description.value }),
    };
    const hasText = Object.keys(changed).length > 0;
    const isContested = clashes(title, task.title) || clashes(description, task.description);

    function save(event: FormEvent<HTMLFormElement>) {
        event.preventDefault();

        if (!hasText) {
            return;
        }

        saves.change(task, changed, () => {
            // Unless they went on typing meanwhile...
            setTitle((now) => (now?.value === title?.value ? undefined : now));
            setDescription((now) => (now?.value === description?.value ? undefined : now));
        });
    }

    return (
        <>
            <Dialog
                open
                disablePointerDismissal={hasText || comment.trim() !== ''}
                onOpenChange={() =>
                    hasText || comment.trim() !== '' ? setLeaving(true) : onClose()
                }
            >
                <DialogContent size="md">
                    <DialogHeader>
                        <DialogTitle>Task #{task.number}</DialogTitle>
                    </DialogHeader>
                    <form onSubmit={save} className="space-y-4">
                        <Field
                            label="Title"
                            hint={
                                clashes(title, task.title)
                                    ? `It says now: ${reveal(task.title)}`
                                    : hiddenIn(title?.value ?? task.title)
                            }
                        >
                            {(control) => (
                                <Input
                                    {...control}
                                    dir="auto"
                                    autoComplete="off"
                                    maxLength={200}
                                    value={title?.value ?? task.title}
                                    onChange={(event) =>
                                        setTitle(typed(title, task.title, event.target.value))
                                    }
                                />
                            )}
                        </Field>
                        <Field
                            label="Description"
                            hint={
                                clashes(description, task.description)
                                    ? `It says now: ${reveal(task.description) || 'nothing'}`
                                    : hiddenIn(description?.value ?? task.description)
                            }
                        >
                            {(control) => (
                                <Textarea
                                    {...control}
                                    dir="auto"
                                    maxLength={10_000}
                                    value={description?.value ?? task.description}
                                    onChange={(event) =>
                                        setDescription(
                                            typed(
                                                description,
                                                task.description,
                                                event.target.value,
                                            ),
                                        )
                                    }
                                />
                            )}
                        </Field>
                        {isContested && (
                            <Problem text="Someone changed this too. Look at what it says now, then save to put yours in its place." />
                        )}
                        {hasText && (
                            <div className="flex justify-end gap-2">
                                <Button
                                    type="button"
                                    variant="ghost"
                                    onClick={() => {
                                        setTitle(undefined);
                                        setDescription(undefined);
                                    }}
                                >
                                    Cancel
                                </Button>
                                <Button type="submit">Save</Button>
                            </div>
                        )}
                    </form>
                    <TaskPicks
                        task={task}
                        doers={doers}
                        onPick={(edit) => saves.change(task, edit)}
                    />
                    <Problem text={saves.problem} />
                    <TaskEntries
                        task={task}
                        comment={comment}
                        onComment={setComment}
                        onRemove={saves.removeComment}
                    />
                    {task.may_delete && (
                        <div className="border-t pt-4">
                            <Button
                                variant="destructive-secondary"
                                size="sm"
                                onClick={() => onDelete(task)}
                            >
                                Delete task
                            </Button>
                        </div>
                    )}
                </DialogContent>
            </Dialog>
            <AlertDialog open={isLeaving} onOpenChange={setLeaving}>
                <AlertDialogContent>
                    <AlertDialogHeader>
                        <AlertDialogTitle>Close without saving?</AlertDialogTitle>
                        <AlertDialogDescription>
                            What you typed here isn’t saved yet.
                        </AlertDialogDescription>
                    </AlertDialogHeader>
                    <AlertDialogFooter>
                        <AlertDialogCancel>Keep typing</AlertDialogCancel>
                        <AlertDialogAction onClick={onClose}>Close</AlertDialogAction>
                    </AlertDialogFooter>
                </AlertDialogContent>
            </AlertDialog>
        </>
    );
}

/** A field shows text as it is, so what can't be seen in it is spelled out below. */
function hiddenIn(text: string): string | undefined {
    const revealed = reveal(text);

    return revealed === text ? undefined : `This has characters you can’t see: ${revealed}`;
}
