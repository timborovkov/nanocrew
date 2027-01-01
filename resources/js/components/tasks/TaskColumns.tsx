import { PlusIcon } from 'lucide-react';
import { useState } from 'react';
import type { PointerEvent, ReactNode, RefObject } from 'react';
import { createPortal, flushSync } from 'react-dom';

import BoardCard, { CardFace, SURFACE } from '@/components/tasks/BoardCard';
import NewCard from '@/components/tasks/NewCard';
import { StatusSign } from '@/components/tasks/signs';
import type { TaskActions } from '@/components/tasks/TaskMenu';
import { Button } from '@/components/ui/button';
import type { NewTask } from '@/lib/new-tasks';
import { reveal } from '@/lib/reveal';
import { isOpen, landingPlace, LATEST, STATUSES, statusIn } from '@/lib/tasks';
import type { TaskCard, TaskColumn, TaskStatus } from '@/lib/tasks';
import { useCardDrag } from '@/lib/use-card-drag';
import type { Held } from '@/lib/use-card-drag';
import { cn } from '@/lib/utils';

const FOLD = 'fold-column';
const UNFOLD = 'unfold-column';

interface Props {
    columns: TaskColumn[];
    /** The one that shows where there's only room for one. */
    chosen: TaskStatus;
    /** The one with an empty card at its end. */
    adding: TaskStatus | undefined;
    /** What was just added and isn't saved yet. */
    coming: readonly NewTask[];
    actions: TaskActions;
    onChoose: (status: TaskStatus) => void;
    onAdding: (status: TaskStatus | undefined) => void;
    onAdd: (title: string, status: TaskStatus) => void;
    onMore: () => void;
}

/** Columns side by side, or one of them with buttons for the others where the screen is narrow. */
export default function TaskColumns({ columns, chosen, adding, onChoose, ...rest }: Props) {
    const [isUnfolded, setUnfolded] = useState(false);
    const { held, board, hand, grab } = useCardDrag((task, status) => {
        if (statusIn(columns, task) !== status) {
            rest.actions.onMove(task, status);
        }
    });
    // Someone else can move it while it's in the hand...
    const from = held && statusIn(columns, held.task);
    const over = held?.over === from ? undefined : held?.over;

    /** The button for that is somewhere else then, and takes the focus. */
    function fold(folds: boolean) {
        flushSync(() => setUnfolded(!folds));
        document.getElementById(folds ? UNFOLD : FOLD)?.focus();
    }

    return (
        <div
            className={cn(
                '@container flex min-h-0 flex-1 flex-col',
                // Whatever every part of every card has to take over makes picking one up slow...
                held && 'cursor-grabbing [&_li]:pointer-events-none',
            )}
        >
            <div role="group" aria-label="Column" className="flex gap-1 px-3 pt-3 @3xl:hidden">
                {columns.map(({ status, count }) => (
                    <Button
                        key={status}
                        id={`column-${status}`}
                        data-column={status}
                        variant="ghost"
                        size="sm"
                        aria-pressed={status === chosen}
                        aria-label={`${STATUSES[status]}, ${count}`}
                        className={cn(
                            'flex-1 gap-1.5 px-2 font-normal text-muted-foreground aria-pressed:grow-4 aria-pressed:bg-muted aria-pressed:font-medium aria-pressed:text-foreground pointer-coarse:h-11',
                            status === over && 'bg-accent ring-2 ring-ring/50',
                        )}
                        onClick={() => onChoose(status)}
                    >
                        <StatusSign status={status} />
                        {status === chosen && STATUSES[status]}
                        <span className="text-muted-foreground tabular-nums">{count}</span>
                    </Button>
                ))}
            </div>
            <div ref={board} className="flex min-h-0 flex-1 gap-3 @3xl:overflow-x-auto @3xl:px-3">
                {columns.map((column) => (
                    <Column
                        key={column.status}
                        {...rest}
                        column={column}
                        isChosen={column.status === chosen}
                        isAdding={column.status === adding}
                        held={held}
                        isOver={column.status === over}
                        onGrab={grab}
                        onUnfold={column.status === 'wont_do' ? () => fold(isUnfolded) : undefined}
                        isFolded={column.status === 'wont_do' && !isUnfolded}
                    />
                ))}
            </div>
            {held && <Hand held={held} hand={hand} into={held.isFolded ? over : undefined} />}
        </div>
    );
}

interface HandProps {
    held: Held;
    hand: RefObject<HTMLDivElement | null>;
    /** The column it goes to, where nothing else says so. */
    into: TaskStatus | undefined;
}

/** The card that follows the mouse or finger. */
function Hand({ held, hand, into }: HandProps) {
    return createPortal(
        <div
            ref={hand}
            aria-hidden="true"
            style={{ width: held.width }}
            className="pointer-events-none fixed top-0 left-0 z-50"
        >
            <div className={cn(SURFACE, 'rotate-1 shadow-lg ring-1 ring-border')}>
                <CardFace task={held.task} />
            </div>
            {into && (
                <p className="mx-auto mt-2 flex w-fit items-center gap-2 rounded-lg bg-popover px-3 py-1.5 text-body font-medium shadow-lg ring-1 ring-border">
                    <StatusSign status={into} /> Move to {STATUSES[into]}
                </p>
            )}
        </div>,
        document.body,
    );
}

interface ColumnProps extends Omit<Props, 'columns' | 'chosen' | 'adding' | 'onChoose'> {
    column: TaskColumn;
    isChosen: boolean;
    isAdding: boolean;
    held: Held | undefined;
    /** Whether the card in someone's hand would land here. */
    isOver: boolean;
    onGrab: (event: PointerEvent<HTMLElement>, task: TaskCard) => void;
    /** Only a line at the side, where there's room for more than one column. */
    isFolded: boolean;
    onUnfold: (() => void) | undefined;
}

function Column({ column, isChosen, isFolded, onUnfold, ...rest }: ColumnProps) {
    const { status, count } = column;

    return (
        <>
            {isFolded && (
                <button
                    id={UNFOLD}
                    type="button"
                    data-column={status}
                    aria-expanded="false"
                    className={cn(
                        'my-1.5 hidden w-9 shrink-0 flex-col items-center gap-2 rounded-lg py-2.5 text-body text-muted-foreground outline-none hover:bg-card hover:text-foreground focus-visible:ring-3 focus-visible:ring-ring/50 @3xl:flex',
                        rest.isOver && 'bg-accent ring-2 ring-ring/50',
                    )}
                    onClick={onUnfold}
                >
                    <StatusSign status={status} />
                    <span className="[text-orientation:sideways] [writing-mode:vertical-rl]">
                        {STATUSES[status]}
                    </span>
                    <span className="tabular-nums">{count}</span>
                </button>
            )}
            <section
                aria-labelledby={`heading-${status}`}
                data-column={status}
                className={cn(
                    'group/column min-h-0 min-w-0 flex-1 flex-col @3xl:flex @3xl:max-w-76 @3xl:min-w-62',
                    isChosen ? 'flex' : 'hidden',
                    isFolded && '@3xl:hidden',
                )}
            >
                <div className="flex h-11 shrink-0 items-center gap-2 pr-1 pl-4 @max-3xl:sr-only">
                    <StatusSign status={status} />
                    <h2 id={`heading-${status}`} className="text-body font-medium">
                        {STATUSES[status]}
                    </h2>
                    <span className="text-body text-muted-foreground tabular-nums">{count}</span>
                    {onUnfold ? (
                        <Button
                            id={FOLD}
                            variant="ghost"
                            size="xs"
                            className="ml-auto"
                            onClick={onUnfold}
                        >
                            Fold
                        </Button>
                    ) : (
                        <Button
                            variant="ghost"
                            size="icon-xs"
                            aria-label={`Add a task to ${STATUSES[status]}`}
                            className="ml-auto text-muted-foreground opacity-0 group-hover/column:opacity-100 focus-visible:opacity-100 pointer-coarse:opacity-100"
                            onClick={() => rest.onAdding(status)}
                        >
                            <PlusIcon className="size-4" />
                        </Button>
                    )}
                </div>
                <Cards column={column} {...rest} />
            </section>
        </>
    );
}

type CardsProps = Omit<ColumnProps, 'isChosen' | 'isFolded' | 'onUnfold'>;

function Cards({ column, held, isOver, isAdding, coming, onGrab, ...rest }: CardsProps) {
    const { status, count, tasks } = column;
    const [isWhole, setWhole] = useState(() => isOpen(status));
    const shown = isWhole ? tasks : tasks.slice(0, LATEST);
    const place = held && isOver ? landingPlace(held.task, status, shown) : undefined;
    const cards = shown.map((task) => (
        <BoardCard
            key={task.id}
            task={task}
            actions={rest.actions}
            isHeld={task.id === held?.task.id}
            onGrab={onGrab}
        />
    ));

    if (held && place !== undefined) {
        cards.splice(place, 0, <Landing key="landing" height={held.height} />);
    }

    return (
        <div className="min-h-0 flex-1 overflow-y-auto px-3 pt-3 pb-4 @3xl:px-1">
            <ul className="space-y-2">{cards}</ul>
            <div className={cn(cards.length > 0 && 'mt-2')}>
                {coming
                    .filter((task) => task.status === status)
                    .map(({ key, title }) => (
                        <p
                            key={key}
                            dir="auto"
                            className={cn(
                                SURFACE,
                                'mb-2 line-clamp-2 p-3 wrap-anywhere text-muted-foreground',
                            )}
                        >
                            {reveal(title)}
                        </p>
                    ))}
                {isAdding && (
                    <NewCard
                        status={status}
                        onAdd={rest.onAdd}
                        onClose={() => rest.onAdding(undefined)}
                    />
                )}
                {!isAdding && count > shown.length && (
                    <Quiet onClick={isWhole ? rest.onMore : () => setWhole(true)}>
                        {(count - shown.length).toLocaleString()} more
                    </Quiet>
                )}
                {!isAdding && isOpen(status) && (
                    <Quiet onClick={() => rest.onAdding(status)}>
                        <PlusIcon /> Add task
                    </Quiet>
                )}
            </div>
        </div>
    );
}

/** Where a card goes once it's dropped. The order in a column isn't up to whoever drops it. */
function Landing({ height }: { height: number }) {
    return (
        <li
            ref={(element) => element?.scrollIntoView({ block: 'nearest' })}
            aria-hidden="true"
            style={{ height }}
            className="rounded-lg border border-dashed border-ring/60 bg-accent/40"
        />
    );
}

function Quiet(props: { onClick: () => void; children: ReactNode }) {
    return (
        <Button
            variant="ghost"
            className="w-full justify-start px-3 font-normal text-muted-foreground"
            {...props}
        />
    );
}
