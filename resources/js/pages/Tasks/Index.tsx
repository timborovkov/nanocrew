import { Head, router, usePage } from '@inertiajs/react';
import { EllipsisIcon, PlusIcon, SquareKanbanIcon, TableIcon, Trash2Icon } from 'lucide-react';
import { useEffect, useRef, useState } from 'react';

import PageHeader from '@/components/PageHeader';
import Problem from '@/components/Problem';
import BoardStatus from '@/components/tasks/BoardStatus';
import type { Done, Offer } from '@/components/tasks/BoardStatus';
import DeletedTasks from '@/components/tasks/DeletedTasks';
import NotAdded from '@/components/tasks/NotAdded';
import { StatusSign } from '@/components/tasks/signs';
import TaskColumns from '@/components/tasks/TaskColumns';
import TaskDialog from '@/components/tasks/TaskDialog';
import TaskFilters from '@/components/tasks/TaskFilters';
import type { TaskActions } from '@/components/tasks/TaskMenu';
import TaskTable from '@/components/tasks/TaskTable';
import { Button } from '@/components/ui/button';
import {
    DropdownMenu,
    DropdownMenuContent,
    DropdownMenuItem,
    DropdownMenuSeparator,
    DropdownMenuTrigger,
} from '@/components/ui/dropdown-menu';
import { useTaskProps } from '@/lib/feed';
import { useNewTasks } from '@/lib/new-tasks';
import type { NewTask } from '@/lib/new-tasks';
import {
    addressOf,
    doersOf,
    MORE,
    readLook,
    statusIn,
    statusOf,
    TASK_PROPS,
    taskAt,
    withMoves,
} from '@/lib/tasks';
import type {
    DeletedTask,
    Look,
    TaskBoard,
    TaskCard,
    TaskDetail,
    TaskEntry,
    TaskHistory,
    TaskMove,
    TaskStatus,
    View,
} from '@/lib/tasks';
import type { SharedProps } from '@/lib/types';
import { useTaskSaves } from '@/lib/use-task-saves';

interface Props {
    board: TaskBoard;
    /** The one that's open. */
    task: TaskDetail | null;
    entries: TaskHistory | null;
    /** What can still be brought back, only while someone looks at that. */
    deleted: DeletedTask[];
    people: { id: number; name: string }[];
    /** The address this answers. */
    asked: string;
    /** What they moved last themselves. */
    moved: TaskMove | null;
}

/** Fewer than this fit on the screen, so there's nothing to search. */
const SEARCH_FROM = 8;

const VIEWS = [
    { view: 'board', label: 'Board', icon: SquareKanbanIcon },
    { view: 'table', label: 'Table', icon: TableIcon },
] as const;

/** What there is to do in a space. */
export default function Index({ task, entries, deleted, people, asked, ...rest }: Props) {
    const { props, url } = usePage<SharedProps>();
    const { space, crew, userId, userName } = props;
    const look = readLook(url);
    const [column, setColumn] = useState<TaskStatus>('todo');
    const [done, setDone] = useState<Done>();
    // It's only taken back if nothing else was said since...
    const unsay = (id: number, next?: Done) => setDone((now) => (now?.id === id ? next : now));
    const [cleared, setCleared] = useState(0);
    const [adding, setAdding] = useState<TaskStatus>();
    const saves = useTaskSaves({ tasks: shownIn(rest.board, task), open: task, moved: rest.moved });
    const board = withMoves(rest.board, saves.moves);
    const doers = doersOf(people, crew, userId ?? 0);

    useTaskProps(TASK_PROPS, space.id);
    useNewerEntries(task?.as_of, entries?.as_of);

    // An answer to what they looked at before can come last...
    const isLate = addressOf(space.id, look) !== addressOf(space.id, readLook(asked));

    useEffect(() => {
        if (isLate) {
            router.reload({ only: TASK_PROPS });
        }
    }, [isLate]);

    const { open, isGone, isMissing, setRemoved } = useOpenTask(task, look.task);
    const show = (next: Partial<Look>, replace = false, onSuccess?: () => void) => {
        // The address may have changed while they typed...
        const now = readLook(window.location.href);

        router.get(
            addressOf(space.id, { ...now, ...next }),
            {},
            {
                only: next.task ? [...TASK_PROPS, 'entries'] : TASK_PROPS,
                preserveState: true,
                preserveScroll: true,
                replace,
                onSuccess,
            },
        );
    };
    const remove = (one: TaskCard) => {
        const said: Done = {
            id: nextId(),
            before: 'Deleted “',
            title: one.title,
            after: '”.',
            offer: { kind: 'restore', id: one.id, status: statusIn(board.columns, one) },
        };

        focusOn(neighbourOf(one.id));
        setRemoved(one.id);
        setDone(said);
        saves.remove(one, {
            onSaved: () => {
                if (readLook(window.location.href).task === one.number) {
                    show({ task: undefined }, true);
                }
            },
            onFailed: () => {
                setRemoved(undefined);
                unsay(said.id);
            },
        });
    };
    const move = (one: TaskCard, to: TaskStatus) => {
        let saved: TaskMove | undefined;
        const said: Done = {
            id: nextId(),
            before: 'Moved “',
            title: one.title,
            after: '” to ',
            to,
            offer: {
                kind: 'back',
                title: one.title,
                task: one.id,
                saved: () => saved,
                from: statusIn(board.columns, one),
            },
        };

        setDone(said);
        focusOn(one.id);
        saves.change(
            one,
            { status: to },
            {
                onSaved: (moved) => {
                    saved = moved;

                    // Someone else had put it there already, so there's nothing to undo...
                    if (!moved) {
                        unsay(said.id, { ...said, offer: undefined });
                    }
                },
                onFailed: () => unsay(said.id),
            },
        );
    };
    const showAll = () => show({ find: '', who: '' }, true, () => setCleared((times) => times + 1));
    const showMore = () => show({ most: look.most + MORE }, true);
    const take = (offer: Offer) => {
        setDone(undefined);

        if (offer.kind === 'all') {
            showAll();
        } else if (offer.kind === 'more') {
            showMore();
        } else if (offer.kind === 'restore') {
            saves.restore(
                offer.id,
                () => {
                    setRemoved(undefined);
                    focusOn(offer.id);
                },
                offer.status,
            );
        } else {
            saves.takeBack(offer.task, offer.saved, offer.from);
            setDone({ id: nextId(), before: 'Moved “', title: offer.title, after: '” back.' });
            focusOn(offer.task);
        }
    };
    const added = useNewTasks(space.id, userId ?? 0, (title, now) =>
        setDone(sayAdded(title, now, readLook(window.location.href))),
    );
    const actions = useSteadyActions({
        onOpen: ({ number }) => show({ task: number }),
        onMove: move,
        onDelete: remove,
    });
    const isFiltered = look.find !== '' || look.who !== '';

    return (
        <div className="flex h-full min-w-0 flex-col">
            <Head title="Tasks" />
            <PageHeader>
                <h1 className="min-w-0 flex-1 truncate text-body font-medium max-md:text-heading1 max-md:font-bold">
                    Tasks
                </h1>
                {look.view !== 'deleted' && (board.total > SEARCH_FROM || isFiltered) && (
                    <TaskFilters
                        // The search keeps what someone types, so it starts anew...
                        key={cleared}
                        look={look}
                        doers={doers}
                        onLook={(next) => show(next, true)}
                    />
                )}
                <Views chosen={look.view} onChoose={(view) => show({ view })} />
            </PageHeader>
            {!open && <Problem text={saves.problem} className="px-4 pt-3" />}
            {isMissing && <Missing number={look.task} />}
            <NotAdded tasks={added.failed} onRetry={added.retry} onDiscard={added.discard} />
            {look.view === 'deleted' ? (
                <div className="min-h-0 flex-1 overflow-y-auto p-4">
                    <DeletedTasks
                        tasks={deleted}
                        onRestore={(one) =>
                            saves.restore(one.id, () =>
                                setDone({
                                    id: nextId(),
                                    before: '“',
                                    title: one.title,
                                    after: '” is back.',
                                }),
                            )
                        }
                    />
                </div>
            ) : (
                <Tasks
                    board={board}
                    look={look}
                    chosen={column}
                    adding={adding}
                    coming={added.coming}
                    actions={actions}
                    onChoose={setColumn}
                    onAdding={setAdding}
                    onStart={() => {
                        setColumn('todo');
                        setAdding('todo');

                        if (look.view !== 'board') {
                            show({ view: 'board' });
                        }
                    }}
                    onAdd={added.add}
                    onMore={showMore}
                    onAll={showAll}
                />
            )}
            <BoardStatus
                done={done}
                onTake={take}
                onColumn={(status) => {
                    setColumn(status);
                    // On a wide screen, where it may be out of sight...
                    document
                        .getElementById(`heading-${status}`)
                        ?.scrollIntoView({ block: 'nearest', inline: 'nearest' });
                }}
                onHide={() => setDone(undefined)}
            />
            {open && (
                <TaskDialog
                    key={open.id}
                    task={{ ...open, status: statusOf(open, saves.moves) }}
                    isGone={isGone && !isLate}
                    entries={entriesOf(open, entries)}
                    doers={doersOf(people, crew, userId ?? 0, open.doer)}
                    you={userName ?? ''}
                    actions={actions}
                    saves={saves}
                    onClose={() => {
                        show({ task: undefined }, true);
                        focusOn(open.id);
                    }}
                />
            )}
        </div>
    );
}

let lastId = 0;

function nextId(): number {
    lastId += 1;

    return lastId;
}

/** The same functions each time, so a card is only drawn again when something on it changed. */
function useSteadyActions(actions: TaskActions): TaskActions {
    const latest = useRef(actions);

    useEffect(() => {
        latest.current = actions;
    });

    const [steady] = useState<TaskActions>(() => ({
        onOpen: (task) => latest.current.onOpen(task),
        onMove: (task, status) => latest.current.onMove(task, status),
        onDelete: (task) => latest.current.onDelete(task),
    }));

    return steady;
}

/** The task that's open. It stays when someone else deletes it, with whatever was typed there. */
function useOpenTask(sent: TaskDetail | null, number: number | undefined) {
    const task = taskAt(sent, number);
    const [last, setLast] = useState(task);
    // What they delete themselves is gone from here at once...
    const [removed, setRemoved] = useState<number>();

    if (task && task !== last) {
        setLast(task);
        // It's still there, so that didn't work...
        setRemoved(undefined);
    }

    const kept = last?.number === number && last?.id !== removed ? last : null;

    const isMissing = number !== undefined && !sent && last?.number !== number;

    return { open: task ?? kept, isGone: !task, isMissing, setRemoved };
}

function Missing({ number }: { number: number | undefined }) {
    return (
        number && (
            <p role="status" className="px-4 pt-3 text-body text-muted-foreground">
                There’s no task {number} here. It may have been deleted.
            </p>
        )
    );
}

/** Read what was said and done again, but only when there's more of it. */
function useNewerEntries(wanted: string | undefined, shown: string | undefined): void {
    useEffect(() => {
        if (wanted !== undefined && wanted !== shown) {
            router.reload({ only: ['entries'] });
        }
    }, [wanted, shown]);
}

const NO_ENTRIES: TaskEntry[] = [];

function entriesOf(task: TaskDetail, entries: TaskHistory | null): TaskEntry[] {
    // Those of the task that was open before may still be here...
    return entries?.as_of.startsWith(`${task.id}-`) ? entries.all : NO_ENTRIES;
}

/** A new task may not be among those on screen, and nobody should have to wonder where it went. */
function sayAdded(title: string, board: TaskBoard, look: Look): Done {
    const line = title.replace(/\s+/g, ' ');
    const isShown = board.columns.some(({ tasks }) => tasks.some((task) => task.title === line));

    const id = nextId();

    if (isShown) {
        return { id, before: 'Added “', title, after: '”.' };
    }

    return look.find || look.who
        ? {
              id,
              before: 'Added “',
              title,
              after: '”, which doesn’t match.',
              offer: { kind: 'all' },
          }
        : { id, before: 'Added “', title, after: '” further down.', offer: { kind: 'more' } };
}

interface TasksProps {
    board: TaskBoard;
    look: Look;
    chosen: TaskStatus;
    adding: TaskStatus | undefined;
    coming: readonly NewTask[];
    actions: TaskActions;
    onChoose: (status: TaskStatus) => void;
    onAdding: (status: TaskStatus | undefined) => void;
    onStart: () => void;
    onAdd: (title: string, status: TaskStatus) => void;
    onMore: () => void;
    onAll: () => void;
}

function Tasks({ board, look, onAll, onStart, ...rest }: TasksProps) {
    if (board.total === 0 && !rest.adding) {
        return (
            <div className="flex flex-1 flex-col items-center justify-center gap-4 px-6 pb-14 text-center">
                <div className="mb-1 flex gap-3">
                    {board.columns.map(({ status }) => (
                        <StatusSign key={status} status={status} className="size-5.25" />
                    ))}
                </div>
                <h2 className="text-heading2 font-semibold text-balance">
                    What does everyone here need to get done?
                </h2>
                <p className="max-w-sm text-body text-muted-foreground">
                    Add tasks and move them along together. Everyone sees a change at once.
                </p>
                <Button onClick={onStart}>
                    <PlusIcon /> Add the first task
                </Button>
            </div>
        );
    }

    if ((look.find || look.who) && board.columns.every(({ count }) => count === 0)) {
        return (
            <div className="flex items-center gap-3 p-4 text-body text-muted-foreground">
                <p>Nothing matches.</p>
                <Button variant="secondary" size="sm" onClick={onAll}>
                    Show all
                </Button>
            </div>
        );
    }

    if (look.view === 'table') {
        return (
            <div className="@container min-h-0 flex-1 overflow-y-auto px-1 pb-4 sm:px-3">
                <TaskTable columns={board.columns} actions={rest.actions} onMore={rest.onMore} />
            </div>
        );
    }

    return <TaskColumns columns={board.columns} {...rest} />;
}

function Views({ chosen, onChoose }: { chosen: View; onChoose: (view: View) => void }) {
    return (
        <div className="flex shrink-0 items-center gap-1">
            <div role="group" aria-label="View" className="hidden gap-0.5 @md/header:flex">
                {VIEWS.map(({ view, label, icon: Icon }) => (
                    <Button
                        key={view}
                        variant="ghost"
                        size="icon"
                        aria-label={label}
                        title={label}
                        aria-pressed={view === chosen}
                        className="text-muted-foreground aria-pressed:bg-muted aria-pressed:text-foreground"
                        onClick={() => onChoose(view)}
                    >
                        <Icon />
                    </Button>
                ))}
            </div>
            <DropdownMenu>
                <DropdownMenuTrigger
                    render={
                        <Button
                            variant="ghost"
                            size="icon"
                            aria-label="More"
                            className="text-muted-foreground"
                        />
                    }
                >
                    <EllipsisIcon />
                </DropdownMenuTrigger>
                <DropdownMenuContent align="end" className="w-44">
                    {VIEWS.map(({ view, label, icon: Icon }) => (
                        <DropdownMenuItem key={view} onClick={() => onChoose(view)}>
                            <Icon /> {label}
                        </DropdownMenuItem>
                    ))}
                    <DropdownMenuSeparator />
                    <DropdownMenuItem onClick={() => onChoose('deleted')}>
                        <Trash2Icon /> Deleted tasks
                    </DropdownMenuItem>
                </DropdownMenuContent>
            </DropdownMenu>
        </div>
    );
}

/** Every task on screen, with the version it has there. */
function shownIn(board: TaskBoard, task: TaskDetail | null): TaskCard[] {
    const tasks = board.columns.flatMap((column) => column.tasks);

    return task ? [...tasks, task] : tasks;
}

/** The task above or below, where someone goes on once this one is gone. */
function neighbourOf(task: number): number | undefined {
    const row = document.getElementById(`task-${task}`)?.closest('li, tr');
    const buttons = [row?.nextElementSibling, row?.previousElementSibling].map((next) =>
        next?.querySelector('[id^=task-]'),
    );

    return Number(buttons.find(Boolean)?.id.replace('task-', '')) || undefined;
}

/** What someone used may be gone or somewhere else now, so the focus goes along. */
function focusOn(task: number | undefined): void {
    // Once React has drawn it, and the menu or dialog that was open let go of the focus...
    setTimeout(() => {
        const places = [
            document.getElementById(`task-${task}`),
            ...document.querySelectorAll<HTMLElement>('[id^=column-][aria-pressed=true]'),
            ...document.querySelectorAll<HTMLElement>('main button[aria-label^="Add a task"]'),
        ];

        // They may be on to something else by now...
        if (document.activeElement === document.body) {
            places.find((place) => place?.offsetParent)?.focus();
        }
    }, 150);
}
