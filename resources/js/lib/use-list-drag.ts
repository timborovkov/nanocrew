import { useEffect, useRef, useState } from 'react';
import type { PointerEvent } from 'react';

import { followPointer } from '@/lib/drag';
import { behind, gapAt } from '@/lib/order';

/** Where a dragged row would land. */
const LINE_ABOVE =
    'before:absolute before:inset-x-0 before:top-0 before:h-0.5 before:bg-foreground';
const LINE_BELOW = 'after:absolute after:inset-x-0 after:bottom-0 after:h-0.5 after:bg-foreground';

interface Drag {
    id: string;
    /** How many rows are above the place where it would land. */
    gap: number;
}

/**
 * Lets people move the rows of a list that have a `data-id`, with a mouse, or with a finger that
 * rests on one first. `onDrop` gets what a row was dropped behind, and null puts it first.
 */
export function useListDrag<List extends HTMLElement>(
    onDrop: (id: string, after: string | null) => void,
) {
    const list = useRef<List>(null);
    const [drag, setDrag] = useState<Drag>();
    const letGo = useRef<() => void>(undefined);
    // The list can change while a row is in the hand, so what counts is how it is on the drop...
    const drop = useRef(onDrop);

    useEffect(() => {
        drop.current = onDrop;
    }, [onDrop]);

    useEffect(() => () => letGo.current?.(), []);

    // Read when they're needed, because one may go meanwhile...
    const rows = () => [
        ...(list.current?.querySelectorAll<HTMLElement>(':scope > [data-id]') ?? []),
    ];

    function grab(event: PointerEvent, id: string) {
        const onButton = (event.target as Element).closest('button, [role=menu]');

        if (event.button !== 0 || !event.isPrimary || onButton || rows().length < 2) {
            return;
        }

        let gap = 0;

        const stop = followPointer(event.nativeEvent, event.currentTarget, {
            onStart: () => {
                letGo.current = stop;
            },
            onMove: (_, y) => {
                const middles = rows().map((row) => {
                    const { top, height } = row.getBoundingClientRect();

                    return top + height / 2;
                });

                gap = gapAt(middles, y);
                setDrag({ id, gap });
            },
            onEnd: (isDropped) => {
                const ids = rows().map((row) => row.dataset.id ?? '');
                const after = behind(ids, id, gap);

                letGo.current = undefined;
                setDrag(undefined);

                if (isDropped && after !== undefined) {
                    drop.current(id, after);
                }
            },
        });
    }

    /** The line that shows where it would land, for the row at an index. Only `count` rows move. */
    function lineAt(index: number, count: number): string | undefined {
        if (drag?.gap === index && index < count) {
            return LINE_ABOVE;
        }

        return drag?.gap === count && index === count - 1 ? LINE_BELOW : undefined;
    }

    return { list, dragged: drag?.id, grab, lineAt };
}
