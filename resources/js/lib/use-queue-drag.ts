import { useRef, useState } from 'react';
import type { PointerEvent } from 'react';

import { followPointer } from '@/lib/drag';
import { behind, gapAt, moveQueued } from '@/lib/queue';

interface Drag {
    id: number;
    /** How many messages are above the place where it would land. */
    gap: number;
}

/** Move a queued message with a mouse, or with a finger that rests on it first. */
export function useQueueDrag(onProblem: (problem: string | undefined) => void) {
    const list = useRef<HTMLOListElement>(null);
    const [drag, setDrag] = useState<Drag>();

    function grab(event: PointerEvent, id: number) {
        const onButton = (event.target as Element).closest('button, [role=menu]');

        if (event.button !== 0 || onButton || list.current?.children.length === 1) {
            return;
        }

        let gap = 0;
        // Read when they're needed, because one may go meanwhile...
        const rows = () => [...(list.current?.children ?? [])] as HTMLElement[];

        followPointer(event.nativeEvent, event.currentTarget, {
            onStart: () => undefined,
            onMove: (_, y) => {
                const middles = rows().map((row) => {
                    const { top, height } = row.getBoundingClientRect();

                    return top + height / 2;
                });

                gap = gapAt(middles, y);
                setDrag({ id, gap });
            },
            onEnd: (isDropped) => {
                const after = behind(
                    rows().map((row) => Number(row.dataset.id)),
                    id,
                    gap,
                );

                setDrag(undefined);

                if (isDropped && after !== undefined) {
                    moveQueued(id, after, onProblem);
                }
            },
        });
    }

    return { list, drag, grab };
}
