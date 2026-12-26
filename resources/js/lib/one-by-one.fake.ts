/** Do something with each, one after the other, for what shares a fake. */
export function oneByOne<T>(items: readonly T[], act: (item: T) => Promise<void>): Promise<void> {
    return items.reduce((before, item) => before.then(() => act(item)), Promise.resolve());
}
