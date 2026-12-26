/** How many rows are above a point, from where the middle of each is. */
export function gapAt(middles: number[], y: number): number {
    return middles.filter((middle) => middle < y).length;
}

/** What a row comes behind once it's dropped there. Null is first, and nothing says it stays. */
export function behind<Id>(ids: Id[], id: Id, gap: number): Id | null | undefined {
    const at = ids.indexOf(id);

    return at === -1 || gap === at || gap === at + 1 ? undefined : (ids[gap - 1] ?? null);
}

/** What a row comes behind once it has moved one place. Null puts it first. */
export function neighbour<Id>(ids: Id[], id: Id, direction: 'up' | 'down'): Id | null | undefined {
    const at = ids.indexOf(id);

    if (direction === 'down') {
        return at === -1 ? undefined : ids[at + 1];
    }

    return at < 1 ? undefined : (ids[at - 2] ?? null);
}
