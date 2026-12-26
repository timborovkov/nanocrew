import { router } from '@inertiajs/react';

type Fields = Record<string, unknown>;

/**
 * What came from the server, with every part that didn't change taken from what was there before. React
 * goes by that to tell what to draw again, so without it one new message would draw a whole chat.
 */
export function keepSame<T>(before: unknown, next: T): T {
    return keep(before, next) as T;
}

function keep(before: unknown, next: unknown): unknown {
    if (Object.is(before, next)) {
        return before;
    }

    if (Array.isArray(before) && Array.isArray(next)) {
        return keepItems(before, next);
    }

    return isFields(before) && isFields(next) ? keepFields(before, next) : next;
}

function keepItems(before: unknown[], next: unknown[]): unknown[] {
    const named = new Map(before.map((item) => [nameOf(item), item]));
    const items = next.map((item, index) => {
        const name = nameOf(item);

        // The oldest messages leave a chat as new ones come, so all others move up...
        return keep(name === undefined ? before[index] : named.get(name), item);
    });

    return isUnchanged(before, items) ? before : items;
}

function isUnchanged(before: unknown[], items: unknown[]): boolean {
    return before.length === items.length && items.every((item, index) => item === before[index]);
}

function keepFields(before: Fields, next: Fields): Fields {
    const names = Object.keys(next);
    const fields = names.map((name) => [name, keep(before[name], next[name])] as const);
    const isSame =
        names.length === Object.keys(before).length &&
        fields.every(([name, value]) => Object.hasOwn(before, name) && value === before[name]);

    return isSame ? before : Object.fromEntries(fields);
}

function nameOf(item: unknown): unknown {
    return isFields(item) ? (item.key ?? item.id) : undefined;
}

function isFields(value: unknown): value is Fields {
    return typeof value === 'object' && value !== null && !Array.isArray(value);
}

/** Whether two have the same in each of their fields, or in each place of a list. */
export function isAlike(one: unknown, other: unknown): boolean {
    if (Object.is(one, other)) {
        return true;
    }

    if (Array.isArray(one) && Array.isArray(other)) {
        return isUnchanged(one, other);
    }

    if (!isFields(one) || !isFields(other)) {
        return false;
    }

    const names = Object.keys(one);

    return (
        names.length === Object.keys(other).length &&
        names.every((name) => Object.hasOwn(other, name) && Object.is(one[name], other[name]))
    );
}

/** Do that with all that comes for the page someone is on. */
export function keepSameProps(): void {
    let shown: { component: string; props: object } | undefined;

    router.on('beforeUpdate', ({ detail: { page } }) => {
        if (shown?.component === page.component) {
            page.props = keepSame(shown.props, page.props);
        }

        shown = page;
    });
    router.on('navigate', ({ detail: { page } }) => {
        shown = page;
    });
}
