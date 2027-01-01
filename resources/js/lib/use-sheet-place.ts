import { useEffect, useState } from 'react';
import type { RefObject } from 'react';

import { cellAt } from '@/lib/comments';
import type { Commenting } from '@/lib/comments';
import { widthOf } from '@/lib/sheets';
import type { Book } from '@/lib/sheets';

interface Cell {
    row: number;
    column: number;
}

const START: Cell = { row: 0, column: 0 };

/** Which sheet and which cell of it someone is at. It goes to the cell of a comment when they ask for that. */
export function useSheetPlace(
    { sheets }: Book,
    table: RefObject<HTMLTableElement | null>,
    commenting?: Commenting,
) {
    const [chosen, setChosen] = useState(0);
    const [at, setAt] = useState(START);
    const { active, asked = 0 } = commenting ?? {};
    const [went, setWent] = useState(asked);

    if (asked !== went) {
        setWent(asked);

        if (active?.kind === 'cell') {
            const number = sheets.findIndex(({ name }) => name === active.sheet);
            const sheet = sheets[number];
            const cell = cellAt(active.cell);

            // A newer version may have less in it...
            if (sheet && cell.row < sheet.rows.length && cell.column < widthOf(sheet)) {
                setChosen(number);
                setAt(cell);
            }
        }
    }

    useEffect(() => {
        if (asked > 0) {
            table.current
                ?.querySelector('[aria-selected="true"]')
                ?.scrollIntoView({ block: 'center', inline: 'center' });
        }
    }, [table, asked]);

    return {
        // Its nano may have taken away the one that was open...
        index: Math.min(chosen, sheets.length - 1),
        at,
        setAt,
        choose: (sheet: number) => {
            setChosen(sheet);
            setAt(START);
        },
    };
}

/** The cells of a sheet that have a comment. */
export function commentedIn(sheet: string, commenting?: Commenting): Cell[] {
    return (commenting?.marks ?? []).flatMap(({ spot }) =>
        spot.kind === 'cell' && spot.sheet === sheet ? [cellAt(spot.cell)] : [],
    );
}
