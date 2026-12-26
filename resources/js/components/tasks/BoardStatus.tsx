import Toast from '@/components/Toast';
import { reveal } from '@/lib/reveal';
import { STATUSES } from '@/lib/tasks';
import type { TaskMove, TaskStatus } from '@/lib/tasks';

/** What someone just did to a task. */
export interface Done {
    /** Another one for each thing they do, also when it says the same. */
    id: number;
    before: string;
    title: string;
    after: string;
    /** The column it went to, which this names at the end. */
    to?: TaskStatus;
    /** What they can do about it. */
    offer?: Offer;
}

export type Offer =
    | { kind: 'restore'; id: number; status: TaskStatus }
    | {
          kind: 'back';
          title: string;
          task: number;
          /** Their move, once it's saved. They can take it back before that. */
          saved: () => TaskMove | undefined;
          from: TaskStatus;
      }
    | { kind: 'all' }
    | { kind: 'more' };

const LABELS: Record<Offer['kind'], string> = {
    restore: 'Undo',
    back: 'Undo',
    all: 'Show all',
    more: 'Show more',
};

interface Props {
    done: Done | undefined;
    onTake: (offer: Offer) => void;
    onColumn: (status: TaskStatus) => void;
    onHide: () => void;
}

/** Says what happened. It only shows with something to do about it, because the rest can be seen. */
export default function BoardStatus({ done, onTake, onColumn, onHide }: Props) {
    const offer = done?.offer;
    const to = done?.to;

    return (
        <Toast
            id={done?.id}
            quiet={!offer}
            offer={offer && { label: LABELS[offer.kind], onTake: () => onTake(offer) }}
            onHide={onHide}
        >
            {done && (
                <>
                    <span className="shrink-0">{done.before}</span>
                    <bdi className="min-w-8 truncate">{reveal(done.title)}</bdi>
                    <span className="shrink-0">{done.after}</span>
                </>
            )}
            {to && (
                <button
                    type="button"
                    className="shrink-0 rounded-sm font-medium underline underline-offset-3 outline-none focus-visible:ring-2 focus-visible:ring-background/60 pointer-coarse:min-h-10"
                    onClick={() => onColumn(to)}
                >
                    {STATUSES[to]}
                </button>
            )}
        </Toast>
    );
}
