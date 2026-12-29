import { useState } from 'react';
import type { FormEvent } from 'react';

import Problem from '@/components/Problem';
import Description from '@/components/tasks/Description';
import TaskEntries from '@/components/tasks/TaskEntries';
import TaskMenu from '@/components/tasks/TaskMenu';
import type { TaskActions } from '@/components/tasks/TaskMenu';
import TaskSide from '@/components/tasks/TaskSide';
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
import { Dialog, DialogContent, DialogTitle } from '@/components/ui/dialog';
import { reveal } from '@/lib/reveal';
import { clashes, isChanged, sinceSaved, typed } from '@/lib/tasks';
import type { DoerOption, TaskDetail, TaskEntry, TextDraft } from '@/lib/tasks';
import { useStay } from '@/lib/use-stay';
import type { TaskSaves } from '@/lib/use-task-saves';
import { cn } from '@/lib/utils';

interface Props {
    /** What it was at last, if someone deleted it. */
    task: TaskDetail;
    isGone: boolean;
    entries: TaskEntry[];
    you: string;
    doers: DoerOption[];
    actions: TaskActions;
    saves: TaskSaves;
    onClose: () => void;
}

/** Everything about one task. What's picked saves at once, and text once they say so. */
export default function TaskDialog({
    task,
    isGone,
    entries,
    you,
    doers,
    actions,
    saves,
    onClose,
}: Props) {
    const { title, description, changed, isContested, setTitle, setDescription } = useTexts(task);
    const [isCommenting, setCommenting] = useState(false);
    const [leaving, setLeaving] = useState<Leave>();
    const hasText = Object.keys(changed).length > 0;
    const hasTyped = hasText || isCommenting;

    useStay(hasTyped, (go) => setLeaving({ go, action: 'Close' }));

    function save(event: FormEvent<HTMLFormElement>) {
        event.preventDefault();

        if (!hasText || isGone) {
            return;
        }

        saves.write(task, changed, () => {
            setTitle((now) => sinceSaved('title', now, changed.title));
            setDescription((now) => sinceSaved('description', now, changed.description));
        });
    }

    function remove() {
        const go = () => actions.onDelete(task);

        if (hasTyped) {
            setLeaving({ go, action: 'Delete' });
        } else {
            go();
        }
    }

    return (
        <>
            <Dialog
                open
                disablePointerDismissal={hasTyped}
                onOpenChange={() =>
                    hasTyped ? setLeaving({ go: onClose, action: 'Close' }) : onClose()
                }
            >
                <DialogContent
                    isFull
                    initialFocus={false}
                    className="h-(--visible) max-h-(--visible) max-w-full content-start gap-0 rounded-none p-0 pt-(--safe-top) pr-(--safe-right) pb-(--safe-bottom) pl-(--safe-left) max-sm:*:data-[slot=dialog-close]:top-[calc(0.5rem+var(--safe-top))] max-sm:*:data-[slot=dialog-close]:right-[calc(0.5rem+var(--safe-right))] sm:h-auto sm:max-h-[min(calc(var(--visible)-4rem),52rem)] sm:max-w-4xl sm:rounded-2xl sm:p-0"
                >
                    <div className="flex h-11 items-center gap-1 pr-11 pl-4 pointer-coarse:h-14 pointer-coarse:pr-13 sm:pl-7">
                        <DialogTitle className="flex-1 pr-0 text-body-sm font-normal text-muted-foreground">
                            Task {task.number}
                        </DialogTitle>
                        {!isGone && (
                            <TaskMenu
                                task={task}
                                actions={{ ...actions, onDelete: remove }}
                                className="size-7"
                            />
                        )}
                    </div>
                    {isGone && (
                        <Gone hasTyped={hasTyped} onRestore={() => saves.restore(task.id)} />
                    )}
                    <form
                        onSubmit={save}
                        className="grid gap-x-10 px-4 sm:px-7 md:grid-cols-[minmax(0,1fr)_15rem] md:grid-rows-[auto_1fr]"
                    >
                        <div className="min-w-0">
                            <textarea
                                aria-label="Title"
                                dir="auto"
                                rows={1}
                                maxLength={200}
                                enterKeyHint="done"
                                className="-mx-1 block field-sizing-content w-[calc(100%+0.5rem)] resize-none rounded-md bg-transparent px-1 text-heading2 font-semibold text-balance outline-none focus:bg-muted"
                                value={title?.value ?? task.title}
                                onChange={(event) =>
                                    setTitle(typed(title, task.title, event.target.value))
                                }
                                onKeyDown={(event) => {
                                    if (event.key === 'Enter' && !event.nativeEvent.isComposing) {
                                        event.preventDefault();
                                        event.currentTarget.form?.requestSubmit();
                                    }
                                }}
                            />
                            <Hint
                                now={clashes(title, task.title) ? task.title : undefined}
                                text={title?.value ?? task.title}
                            />
                        </div>
                        <div
                            inert={isGone}
                            className={cn('mt-3 md:row-span-2 md:mt-0', isGone && 'opacity-50')}
                        >
                            <TaskSide
                                task={task}
                                doers={doers}
                                onPick={(edit) => saves.change(task, edit)}
                            />
                        </div>
                        <div className="mt-3 min-w-0">
                            <Description
                                saved={task.description}
                                draft={
                                    isChanged(description, task.description)
                                        ? description.value
                                        : undefined
                                }
                                isGone={isGone}
                                onType={(text) =>
                                    setDescription(typed(description, task.description, text))
                                }
                            />
                            <Hint
                                now={
                                    clashes(description, task.description)
                                        ? task.description
                                        : undefined
                                }
                                text={description?.value ?? task.description}
                            />
                            {isContested && (
                                <Problem
                                    className="mt-2"
                                    text="Someone changed this too. Look at what it says now, then save to put yours in its place."
                                />
                            )}
                            {hasText && (
                                <div className="mt-3 flex gap-2">
                                    <Button type="submit" size="sm" disabled={isGone}>
                                        Save
                                    </Button>
                                    <Button
                                        type="button"
                                        variant="ghost"
                                        size="sm"
                                        onClick={() => {
                                            setTitle(undefined);
                                            setDescription(undefined);
                                        }}
                                    >
                                        Cancel
                                    </Button>
                                </div>
                            )}
                            <Problem text={saves.problem} className="mt-2" />
                        </div>
                    </form>
                    <div className="px-4 pt-7 pb-6 sm:px-7 sm:pb-7 md:pr-[19.25rem]">
                        <TaskEntries
                            task={task.id}
                            entries={entries}
                            you={you}
                            isGone={isGone}
                            onTyping={setCommenting}
                            onRemove={saves.removeComment}
                        />
                    </div>
                </DialogContent>
            </Dialog>
            <Leaving
                isOpen={leaving !== undefined && !leaving.isOver}
                action={leaving?.action ?? 'Close'}
                onStay={() => setLeaving(leaving && { ...leaving, isOver: true })}
                onClose={() => leaving?.go()}
            />
        </>
    );
}

interface Leave {
    go: () => void;
    action: 'Close' | 'Delete';
    /** They stay after all. It still says the same while it fades. */
    isOver?: boolean;
}

/** What someone types over the title and description, until they save it. */
function useTexts(task: TaskDetail) {
    const [title, setTitle] = useState<TextDraft>();
    const [description, setDescription] = useState<TextDraft>();
    const changed = {
        ...(isChanged(title, task.title) && { title }),
        ...(isChanged(description, task.description) && { description }),
    };
    const isContested = clashes(title, task.title) || clashes(description, task.description);

    return { title, description, changed, isContested, setTitle, setDescription };
}

interface LeavingProps {
    isOpen: boolean;
    action: Leave['action'];
    onStay: () => void;
    onClose: () => void;
}

function Leaving({ isOpen, action, onStay, onClose }: LeavingProps) {
    return (
        <AlertDialog open={isOpen} onOpenChange={onStay}>
            <AlertDialogContent>
                <AlertDialogHeader>
                    <AlertDialogTitle>{action} without saving?</AlertDialogTitle>
                    <AlertDialogDescription>
                        What you typed here isn’t saved yet.
                    </AlertDialogDescription>
                </AlertDialogHeader>
                <AlertDialogFooter>
                    <AlertDialogCancel>Keep typing</AlertDialogCancel>
                    <AlertDialogAction onClick={onClose}>{action}</AlertDialogAction>
                </AlertDialogFooter>
            </AlertDialogContent>
        </AlertDialog>
    );
}

interface GoneProps {
    hasTyped: boolean;
    onRestore: () => void;
}

/** Someone else deleted it while it was open here. */
function Gone({ hasTyped, onRestore }: GoneProps) {
    return (
        <div className="mx-4 mb-4 flex flex-wrap items-center gap-x-4 gap-y-2 rounded-lg bg-muted px-3 py-2 text-body sm:mx-7 dark:bg-accent">
            <p role="alert" className="min-w-0 flex-1 basis-56">
                This task was deleted.
                {hasTyped &&
                    ' What you typed is still here, and you can save it once the task is back.'}
            </p>
            <Button size="sm" onClick={onRestore}>
                Bring it back
            </Button>
        </div>
    );
}

/** A field shows text as it is, so what can't be seen in it is spelled out below. */
function Hint({ text, now }: { text: string; now: string | undefined }) {
    const revealed = reveal(text);
    const hint =
        now !== undefined
            ? `It says now: ${reveal(now) || 'nothing'}`
            : revealed !== text && `This has characters you can’t see: ${revealed}`;

    return hint && <p className="mt-1 text-body-sm wrap-anywhere text-muted-foreground">{hint}</p>;
}
