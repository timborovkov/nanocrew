/** The squares of a pattern, five by five and mirrored. The same number always gives the same one. */
export function cellsOf(seed: number): [number, number][] {
    let state = Math.imul(seed + 7, 2654435761) >>> 0;
    const cells: [number, number][] = [];

    for (let y = 0; y < 5; y++) {
        for (let x = 0; x < 3; x++) {
            state = (Math.imul(state ^ (state >>> 13), 1274126177) + 12345) >>> 0;

            const isEye = y === 2 && x === 1;
            const isBody = x === 2 && y > 0 && y < 4;

            if (!isEye && (isBody || state % 100 < 55)) {
                cells.push([x, y]);

                if (x < 2) {
                    cells.push([4 - x, y]);
                }
            }
        }
    }

    return cells;
}
