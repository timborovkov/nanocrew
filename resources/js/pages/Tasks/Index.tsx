import { Head, router, usePage } from '@inertiajs/react';
import { SquareKanbanIcon, TableIcon, Trash2Icon } from 'lucide-react';
import { useEffect, useRef, useState } from 'react';

import PageHeader from '@/components/PageHeader';
import Problem from '@/components/Problem';
import AddTask from '@/components/tasks/AddTask';
import DeletedTasks from '@/components/tasks/DeletedTasks';
import TaskColumns from '@/components/tasks/TaskColumns';
import TaskDialog from '@/components/tasks/TaskDialog';
import TaskFilters from '@/components/tasks/TaskFilters';
import type { TaskActions } from '@/components/tasks/TaskMenu';
import TaskTable from '@/components/tasks/TaskTable';
import { Button } from '@/components/ui/button';
import { useTaskProps } from '@/lib/feed';
import { reveal } from '@/lib/reveal';
import { addressOf, doersOf, MORE, readLook, STATUSES, TASK_PROPS } from '@/lib/tasks';
import type {
    DeletedTask,
    Look,
    TaskBoard,
    TaskCard,
    TaskDetail,
    TaskStatus,
    View,
} from '@/lib/tasks';
import type { SharedProps } from '@/lib/types';
import { useTaskSaves } from '@/lib/use-task-saves';

interface Props {
    board: TaskBoard;
    /** The one that's open. */
    task: TaskDetail | null;
    /** What can still be brought back, only while someone looks at that. */
    deleted: DeletedTask[];
    people: { id: number; name: string }[];
    /** The address this answers. */
    asked: string;
}

/** Fewer than this fit on the screen, so there's nothing to search. */
const SEARCH_FROM = 8;

const VIEWS = [
    { view: 'board', label: 'Board', icon: SquareKanbanIcon },
    { view: 'table', label: 'Table', icon: TableIcon },
    { view: 'deleted', label: 'Deleted tasks', icon: Trash2Icon },
] as const;

/** What there is to do in a space. */
export default function Index({ board, task, deleted, people, asked }: Props) {
    const { props, url } = usePage<SharedProps>();
    const { space, crew, userId } = props;
    const look = readLook(url);
    const [column, setColumn] = useState<TaskStatus>('todo');
    const [done, setDone] = useState<Done>();
    const [cleared, setCleared] = useState(0);
    const input = useRef<HTMLInputElement>(null);
    const saves = useTaskSaves(shownIn(board, task));
    const doers = doersOf(people, crew, userId ?? 0);

    useTaskProps(TASK_PROPS, space.id);

    // An answer to what they looked at before can come last...
    const isLate = addressOf(space.id, look) !== addressOf(space.id, readLook(asked));

    useEffect(() => {
        if (isLate) {
            router.reload({ only: TASK_PROPS });
        }
    }, [isLate]);

    const show = (next: Partial<Look>, replace = false, onSuccess?: () => void) => {
        // The address may have changed while they typed...
        const now = readLook(window.location.href);

        router.get(
            addressOf(space.id, { ...now, ...next }),
            {},
            { only: TASK_PROPS, preserveState: true, preserveScroll: true, replace, onSuccess },
        );
    };
    const remove = (one: TaskCard) =>
        saves.remove(one, () => {
            setDone({ text: `Deleted “${reveal(one.title)}”.`, undo: one.id });

            if (look.task) {
                show({ task: undefined }, true);
            }

            focusOn(input.current);
        });
    const undo = (id: number) =>
        saves.restore(id, () => {
            setDone(undefined);
            focusOn(input.current);
        });
    const actions: TaskActions = {
        onOpen: ({ number }) => show({ task: number }),
        onMove: (one, status) =>
            saves.change(one, { status }, () => {
                setDone({ text: `Moved “${reveal(one.title)}” to ${STATUSES[status]}.` });
                focusOn(null, one.id);
            }),
        onDelete: remove,
    };
    const isFiltered = look.find !== '' || look.who !== '';

    return (
        <div className="flex h-full min-w-0 flex-col">
            <Head title="Tasks" />
            <PageHeader>
                <h1 className="min-w-0 flex-1 truncate text-body font-medium">Tasks</h1>
                <Views chosen={look.view} onChoose={(view) => show({ view })} />
            </PageHeader>
            <div className="min-h-0 flex-1 space-y-4 overflow-y-auto p-4">
                {look.view !== 'deleted' && (
                    <div className="flex flex-wrap items-start gap-3">
                        <AddTask
                            space={space.id}
                            doer={doers.find(({ value }) => value === look.who)?.value}
                            input={input}
                            onAdded={(title) => {
                                setDone({ text: `Added “${reveal(title)}”.` });
                                setColumn('todo');
                            }}
                        />
                        {(board.total > SEARCH_FROM || isFiltered) && (
                            <TaskFilters
                                // The search keeps what someone types, so it starts anew...
                                key={cleared}
                                look={look}
                                doers={doers}
                                onLook={(next) => show(next, true)}
                            />
                        )}
                    </div>
                )}
                {!task && <Problem text={saves.problem} />}
                {look.task && !task && done?.undo === undefined && (
                    <p role="status" className="text-body text-muted-foreground">
                        There’s no task #{look.task} here. It may have been deleted.
                    </p>
                )}
                <Status done={done} onUndo={undo} />
                {look.view === 'deleted' ? (
                    <DeletedTasks
                        tasks={deleted}
                        onRestore={(one) =>
                            saves.restore(one.id, () =>
                                setDone({ text: `“${reveal(one.title)}” is back.` }),
                            )
                        }
                    />
                ) : (
                    <Tasks
                        board={board}
                        look={look}
                        chosen={column}
                        actions={actions}
                        onChoose={setColumn}
                        onMore={() => show({ most: look.most + MORE }, true)}
                        onAll={() =>
                            show({ find: '', who: '' }, true, () => setCleared(cleared + 1))
                        }
                    />
                )}
            </div>
            {task && (
                <TaskDialog
                    key={task.id}
                    task={task}
                    doers={doersOf(people, crew, userId ?? 0, task.doer)}
                    saves={saves}
                    onDelete={remove}
                    onClose={() => {
                        show({ task: undefined }, true);
                        focusOn(null, task.id);
                    }}
                />
            )}
        </div>
    );
}

/** What someone just did, and the task to bring back if that deleted it. */
interface Done {
    text: string;
    undo?: number;
}

interface StatusProps {
    done: Done | undefined;
    onUndo: (task: number) => void;
}

function Status({ done, onUndo }: StatusProps) {
    const deleted = done?.undo;

    return (
        <p
            role="status"
            className="flex items-center gap-2 text-body text-muted-foreground empty:hidden"
        >
            {done && <span className="min-w-0 truncate">{done.text}</span>}
            {deleted !== undefined && (
                <Button variant="secondary" size="sm" onClick={() => onUndo(deleted)}>
                    Undo
                </Button>
            )}
        </p>
    );
}

interface TasksProps {
    board: TaskBoard;
    look: Look;
    chosen: TaskStatus;
    actions: TaskActions;
    onChoose: (status: TaskStatus) => void;
    onMore: () => void;
    onAll: () => void;
}

function Tasks({ board, look, chosen, actions, onChoose, onMore, onAll }: TasksProps) {
    if (board.total === 0) {
        return <Empty />;
    }

    if ((look.find || look.who) && board.columns.every(({ count }) => count === 0)) {
        return (
            <div className="flex items-center gap-3 text-body text-muted-foreground">
                <p>Nothing matches.</p>
                <Button variant="secondary" size="sm" onClick={onAll}>
                    Show all
                </Button>
            </div>
        );
    }

    if (look.view === 'table') {
        return <TaskTable columns={board.columns} actions={actions} onMore={onMore} />;
    }

    return (
        <TaskColumns
            columns={board.columns}
            chosen={chosen}
            actions={actions}
            onChoose={onChoose}
            onMore={onMore}
        />
    );
}

function Views({ chosen, onChoose }: { chosen: View; onChoose: (view: View) => void }) {
    return (
        <div role="group" aria-label="View" className="flex gap-1">
            {VIEWS.map(({ view, label, icon: Icon }) => (
                <Button
                    key={view}
                    variant="ghost"
                    size="icon"
                    aria-label={label}
                    title={label}
                    aria-pressed={view === chosen}
                    className="text-muted-foreground aria-pressed:bg-accent aria-pressed:text-foreground"
                    onClick={() => onChoose(view)}
                >
                    <Icon />
                </Button>
            ))}
        </div>
    );
}

function Empty() {
    return (
        <div className="mx-auto max-w-sm space-y-2 py-16 text-center">
            <SquareKanbanIcon aria-hidden="true" className="mx-auto size-8 text-muted-foreground" />
            <h2 className="text-heading3 font-medium">Nothing to do yet</h2>
            <p className="text-body text-muted-foreground">
                Write a task above and press Enter. Everyone in this space works from this board.
                Nanos don’t see it.
            </p>
        </div>
    );
}

/** Every task on screen, with the version it has there. */
function shownIn(board: TaskBoard, task: TaskDetail | null): TaskCard[] {
    const tasks = board.columns.flatMap((column) => column.tasks);

    return task ? [...tasks, task] : tasks;
}

/** What someone used may be gone or somewhere else now, so the focus goes along. */
function focusOn(element: HTMLElement | null, task?: number): void {
    // Once React has drawn it, and the menu or dialog that was open let go of the focus...
    setTimeout(() => {
        const card = document.getElementById(`task-${task}`);
        const target = card?.offsetParent
            ? card
            : (element ?? document.querySelector<HTMLElement>('[id^=column-][aria-pressed=true]'));

        // They may be on to something else by now...
        if (document.activeElement === document.body) {
            target?.focus();
        }
    }, 150);
}
