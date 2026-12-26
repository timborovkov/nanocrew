import { reveal } from '@/lib/reveal';
import type { Look as NanoLook } from '@/lib/types';

export type TaskStatus = 'todo' | 'doing' | 'review' | 'done' | 'wont_do';
export type TaskPriority = 'low' | 'normal' | 'high' | 'urgent';

export const STATUSES: Record<TaskStatus, string> = {
    todo: 'To do',
    doing: 'Doing',
    review: 'Review',
    done: 'Done',
    wont_do: 'Won’t do',
};

/** How many of the finished ones show until someone asks for the rest. */
export const LATEST = 5;

export const PRIORITIES: Record<TaskPriority, string> = {
    low: 'Low',
    normal: 'Normal',
    high: 'High',
    urgent: 'Urgent',
};

export interface Doer {
    /** Such as `person-5` or `nano-3`. */
    key: string;
    name: string;
    /** Only a nano has one. */
    face: (NanoLook & { id: number }) | null;
}

export interface TaskCard {
    id: number;
    /** What people call it. */
    number: number;
    /** What someone saw, so nobody writes over what they haven't. */
    version: number;
    title: string;
    status: TaskStatus;
    priority: TaskPriority;
    due_on: string | null;
    doer: Doer | null;
    comments: number;
    may_delete: boolean;
}

export interface TaskColumn {
    status: TaskStatus;
    /** How many there are, of which `tasks` has the first ones. */
    count: number;
    tasks: TaskCard[];
}

export interface TaskBoard {
    columns: TaskColumn[];
    total: number;
}

/** A move of whoever looks, which they can undo as long as it's the last one of that task. */
export interface TaskMove {
    id: number;
    task_id: number;
}

/** Where a task goes once the saves before that are done. */
export interface WaitingMove {
    /** The task's. */
    id: number;
    /** Null once it's to be deleted. */
    status: TaskStatus | null;
}

export interface DeletedTask {
    id: number;
    number: number;
    title: string;
    deleted_at: string;
}

export interface TaskDetail extends TaskCard {
    description: string;
    /** Another one for every change and comment. */
    as_of: string;
}

/** What was said and what happened. Read apart from the task, because it can be a lot. */
export interface TaskHistory {
    as_of: string;
    all: TaskEntry[];
}

interface Written {
    id: number;
    at: string;
    /** Who did it, or for whom a nano did. */
    person: string | null;
    nano: string | null;
}

export interface TaskComment extends Written {
    kind: 'comment';
    text: string;
    may_delete: boolean;
}

export interface TaskChange extends Written {
    kind: 'change';
    part:
        | 'made'
        | 'title'
        | 'description'
        | 'status'
        | 'priority'
        | 'due'
        | 'doer'
        | 'deleted'
        | 'restored';
    before: string | null;
    after: string | null;
    note: string | null;
}

export type TaskEntry = TaskComment | TaskChange;

/** What a save can change. Only what's there does. */
export type TaskEdit = Partial<{
    title: string;
    description: string;
    status: TaskStatus;
    priority: TaskPriority;
    due_on: string | null;
    doer: string | null;
}>;

/** What the board reads again once something was saved. */
export const TASK_PROPS = ['board', 'task', 'deleted', 'people', 'asked', 'moved'];

/** Who did it, and for whom if that was a nano. */
export function writerOf({ person, nano }: Written): string {
    if (nano && person) {
        return `${reveal(nano)}, for ${reveal(person)}`;
    }

    return reveal(nano ?? person ?? '');
}

/** One line of a task's history, after the name of whoever did it. */
export function sayChange({ part, before, after, person }: TaskChange): string {
    const now = after === null ? '' : reveal(after);
    const old = before === null ? '' : reveal(before);

    switch (part) {
        case 'made':
            return 'added this task';
        case 'title':
            return `changed the title from “${old}” to “${now}”`;
        case 'description':
            return 'changed the description';
        case 'status':
            return `moved this from ${nameIn(STATUSES, old)} to ${nameIn(STATUSES, now)}`;
        case 'priority':
            return `changed the priority from ${nameIn(PRIORITIES, old)} to ${nameIn(PRIORITIES, now)}`;
        case 'due':
            return now ? `made this due on ${day(now)}` : 'took away the due date';
        case 'doer':
            if (person === null) {
                return `${old} isn’t here any more, so nobody does this now`;
            }

            return now ? `chose ${now} to do this` : `took ${old} off this`;
        case 'deleted':
            return 'deleted this task';
        case 'restored':
            return 'brought this task back';
    }
}

function nameIn(names: Record<string, string>, code: string): string {
    return names[code] ?? code;
}

function day(date: string): string {
    // Without a time it would be midnight in London, which is the day before in New York...
    return new Date(`${date}T00:00:00`).toLocaleDateString([], { dateStyle: 'medium' });
}

interface Due {
    label: string;
    /** Whether that day is over and the task isn't. */
    late: boolean;
}

/** When a task is due, by the calendar of whoever looks. */
export function dueOf(
    task: Pick<TaskCard, 'due_on' | 'status'>,
    now = new Date(),
): Due | undefined {
    if (!task.due_on) {
        return undefined;
    }

    const due = new Date(`${task.due_on}T00:00:00`);
    const today = new Date(now.getFullYear(), now.getMonth(), now.getDate());
    // Rounded, because a day the clocks change on isn't 24 hours long...
    const away = Math.round((due.getTime() - today.getTime()) / 86_400_000);
    const near = { '-1': 'Yesterday', '0': 'Today', '1': 'Tomorrow' }[String(away)];
    // In December, January needs no year...
    const isNear = Math.abs(away) < 180;

    return {
        label:
            near ??
            due.toLocaleDateString([], {
                day: 'numeric',
                month: 'short',
                year: isNear ? undefined : 'numeric',
            }),
        late: away < 0 && isOpen(task.status),
    };
}

export function isOpen(status: TaskStatus): boolean {
    return status !== 'done' && status !== 'wont_do';
}

const RANKS: Record<TaskPriority, number> = { urgent: 0, high: 1, normal: 2, low: 3 };

/** Where a task goes among those of another column. The same order as in `actions::boards`. */
export function landingPlace(
    task: TaskCard,
    status: TaskStatus,
    tasks: readonly TaskCard[],
): number {
    // The one that's finished last comes first...
    if (!isOpen(status)) {
        return 0;
    }

    const next = tasks.findIndex((other) => isBefore(task, other));

    return next === -1 ? tasks.length : next;
}

function isBefore(one: TaskCard, other: TaskCard): boolean {
    if (one.priority !== other.priority) {
        return RANKS[one.priority] < RANKS[other.priority];
    }

    if (one.due_on !== other.due_on) {
        // No date comes after every date...
        return (one.due_on ?? '~') < (other.due_on ?? '~');
    }

    return one.id < other.id;
}

/** Where a task is now, which can be somewhere else than when someone last looked. */
export function statusIn(columns: readonly TaskColumn[], task: TaskCard): TaskStatus {
    return (
        columns.find(({ tasks }) => tasks.some(({ id }) => id === task.id))?.status ?? task.status
    );
}

/** The board as it is once a task is in another column, to show before the server says so. */
export function moveTask(board: TaskBoard, id: number, status: TaskStatus): TaskBoard {
    const task = board.columns.flatMap(({ tasks }) => tasks).find((one) => one.id === id);

    if (!task || task.status === status) {
        return board;
    }

    const columns = board.columns.map((column) => {
        if (column.status === task.status) {
            return {
                ...column,
                count: column.count - 1,
                tasks: column.tasks.filter((one) => one.id !== id),
            };
        }

        if (column.status === status) {
            const place = landingPlace(task, status, column.tasks);

            return {
                ...column,
                count: column.count + 1,
                tasks: column.tasks.toSpliced(place, 0, { ...task, status }),
            };
        }

        return column;
    });

    return { ...board, columns };
}

/** The column a task will be in then. */
export function statusOf({ id, status }: TaskCard, moves: readonly WaitingMove[]): TaskStatus {
    return moves.findLast((move) => move.id === id)?.status ?? status;
}

/** The board as it will be once these moves are saved. */
export function withMoves(board: TaskBoard, moves: readonly WaitingMove[]): TaskBoard {
    return moves.reduce((next, { id, status }, index) => {
        if (status !== null) {
            return moveTask(next, id, status);
        }

        // Someone may have taken that back already...
        return moves.some((move, later) => later > index && move.id === id)
            ? next
            : withoutTask(next, id);
    }, board);
}

function withoutTask(board: TaskBoard, id: number): TaskBoard {
    return {
        ...board,
        total: board.total - Number(board.columns.some((column) => hasTask(column, id))),
        columns: board.columns.map((column) =>
            hasTask(column, id)
                ? {
                      ...column,
                      count: column.count - 1,
                      tasks: column.tasks.filter((task) => task.id !== id),
                  }
                : column,
        ),
    };
}

function hasTask({ tasks }: TaskColumn, id: number): boolean {
    return tasks.some((task) => task.id === id);
}

interface Named {
    id: number;
    name: string;
}

type NamedNano = Named & NanoLook;

export interface DoerOption extends Omit<Doer, 'key'> {
    value: string;
    label: string;
}

/** Everyone who can be named to do a task, with whoever does it now even if they couldn't be picked. */
export function doersOf(
    people: readonly Named[],
    nanos: readonly NamedNano[],
    you: number,
    now?: Doer | null,
): DoerOption[] {
    const doers: DoerOption[] = [
        ...people.map(({ id, name }) => ({
            value: `person-${id}`,
            label: id === you ? `${reveal(name)} (you)` : reveal(name),
            name,
            face: null,
        })),
        ...nanos.map(({ id, name, glyph, color, picture }) => ({
            value: `nano-${id}`,
            label: reveal(name),
            name,
            face: { id, glyph, color, picture },
        })),
    ];

    if (now && !doers.some(({ value }) => value === now.key)) {
        doers.push({ value: now.key, label: reveal(now.name), name: now.name, face: now.face });
    }

    return doers;
}

/** What someone is typing, and what it said when they began. */
export interface TextDraft {
    base: string;
    value: string;
}

export function typed(draft: TextDraft | undefined, saved: string, value: string): TextDraft {
    return { base: draft?.base ?? saved, value };
}

/** A text as the server keeps it. */
export function asSaved(part: 'title' | 'description', text: string): string {
    return part === 'title' ? text.trim().split(/\s+/).join(' ') : text.trim();
}

export function isChanged(draft: TextDraft | undefined, saved: string): draft is TextDraft {
    return draft !== undefined && draft.value.trim() !== saved;
}

/** What's left to save of a text once this much of it is, if they went on typing meanwhile. */
export function sinceSaved(
    part: 'title' | 'description',
    draft: TextDraft | undefined,
    saved: TextDraft | undefined,
): TextDraft | undefined {
    if (!draft || !saved) {
        return draft;
    }

    return draft.value === saved.value
        ? undefined
        : { base: asSaved(part, saved.value), value: draft.value };
}

/** Whether someone else changed the same text since. */
export function clashes(draft: TextDraft | undefined, saved: string): boolean {
    return isChanged(draft, saved) && draft.base !== saved;
}

/** The answer to a save can be about the task that was open before. */
export function taskAt(task: TaskDetail | null, number: number | undefined): TaskDetail | null {
    return task?.number === number ? task : null;
}

export type View = 'board' | 'table' | 'deleted';

/** What someone looks at. It's in the address, so it stays when the page reloads. */
export interface Look {
    view: View;
    find: string;
    who: string;
    most: number;
    task: number | undefined;
}

const FIRST = 50;
export const MORE = 100;

/** Read what the address says now. Anyone can write anything there. */
export function readLook(url: string): Look {
    const query = new URL(url, 'http://localhost').searchParams;
    const view = query.get('view');
    const number = (name: string) => {
        const value = Number(query.get(name));

        return Number.isSafeInteger(value) && value > 0 ? value : undefined;
    };

    return {
        view: view === 'table' || view === 'deleted' ? view : 'board',
        find: query.get('find') ?? '',
        who: query.get('who') ?? '',
        most: number('most') ?? FIRST,
        task: number('task'),
    };
}

/** The address of a board that looks like this, without what goes by itself. */
export function addressOf(space: number, look: Partial<Look>): string {
    const query = new URLSearchParams();
    const { view, find, who, most, task } = look;

    if (view && view !== 'board') query.set('view', view);
    if (find) query.set('find', find);
    if (who) query.set('who', who);
    if (most && most !== FIRST) query.set('most', String(most));
    if (task) query.set('task', String(task));

    const text = query.toString();

    return `/spaces/${space}/tasks${text && `?${text}`}`;
}

/** What to say when nothing was saved. The first one is the most useful. */
export function problemOf(errors: Record<string, string>): string | undefined {
    return errors.version ?? errors.task ?? errors.added ?? Object.values(errors)[0];
}
