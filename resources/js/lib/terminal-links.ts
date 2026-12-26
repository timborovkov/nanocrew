/** One row of a terminal, by its cells. The second cell of a wide letter is empty. */
export interface Row {
    cells: string[];
    /** It's the rest of the row above, which was too long. */
    goesOn: boolean;
}

interface Cell {
    column: number;
    row: number;
}

/** A web address, and the cells it's in. */
export interface Address {
    text: string;
    from: Cell;
    to: Cell;
}

const ADDRESS = /https?:\/\/[!-~]+/gi;
const NOT_IN_ONE = /["'<>`{}|\\^*!()]/;
/** What ends the sentence that an address is in, and not the address. */
const LAST = /[.,:;?~[\]]+$/;

/** An address over more rows than this is no address. */
const MOST_ROWS = 40;

/** How far from the edge a program may break a line itself. Some leave a margin. */
const MARGIN = 2;

/**
 * The web addresses that go through this row. Programs often break a long one into lines of their own, such
 * as one to sign in with, so those count as one too.
 */
export function addressesIn(row: number, read: (row: number) => Row | undefined): Address[] {
    let first = row;
    let last = row;

    while (row - first < MOST_ROWS && goesOnBelow(read(first - 1), read(first))) {
        first -= 1;
    }

    while (last - row < MOST_ROWS && goesOnBelow(read(last), read(last + 1))) {
        last += 1;
    }

    const { text, cells } = join(first, last, read);

    return [...text.matchAll(ADDRESS)].flatMap(({ 0: found, index }) => {
        const address = (found.split(NOT_IN_ONE, 1)[0] ?? '').replace(LAST, '');
        const from = cells[index];
        const to = cells[index + address.length - 1];

        return from && to && from.row <= row && to.row >= row && webAddress(address)
            ? [{ text: address, from, to }]
            : [];
    });
}

function goesOnBelow(above: Row | undefined, below: Row | undefined): boolean {
    if (!above || !below) {
        return false;
    }

    if (below.goesOn) {
        return true;
    }

    const next = below.cells.join('').trim();

    return (
        above.cells
            .slice(-1 - MARGIN)
            .join('')
            .trim() !== '' &&
        // One word and nothing else, which is neither an address of its own nor where someone types...
        /^[!-~]+$/.test(next) &&
        !/^https?:/i.test(next) &&
        !/[$#%>]$/.test(next)
    );
}

/** The text of these rows, and which cell each letter is in. */
function join(first: number, last: number, read: (row: number) => Row | undefined) {
    let text = '';
    let cells: Cell[] = [];

    for (let row = first; row <= last; row += 1) {
        const { cells: letters, goesOn } = read(row) ?? { cells: [], goesOn: false };
        let start = 0;

        if (row > first && !goesOn) {
            // The program broke it here, so the space around the break isn't part of it...
            text = text.trimEnd();
            cells = cells.slice(0, text.length);
            start = letters.findIndex((letter) => letter.trim() !== '');
        }

        letters.slice(start).forEach((letter, index) => {
            const cell = { column: start + index, row };

            text += letter;
            cells.push(...Array.from(letter.split(''), () => cell));
        });
    }

    return { text, cells };
}

/** The address as a browser would open it, unless it isn't one for the web. */
export function webAddress(text: string): string | null {
    if (!/^https?:/i.test(text) || !URL.canParse(text)) {
        return null;
    }

    return new URL(text).href;
}
