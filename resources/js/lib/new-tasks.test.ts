import { beforeEach, expect, spyOn, test } from 'bun:test';

import { router } from '@inertiajs/react';

import { addTask, readNew } from '@/lib/new-tasks';
import { stepsBetween } from '@/lib/use-stay';

type Visit = NonNullable<Parameters<typeof router.post>[2]>;

const sent: { body: unknown; visit: Visit }[] = [];
const listening = new Set<string>();

Object.assign(globalThis, {
    window: {
        addEventListener: (name: string) => listening.add(name),
        removeEventListener: (name: string) => listening.delete(name),
    },
});

beforeEach(() => {
    sent.length = 0;
    spyOn(router, 'post').mockImplementation((_url, body, visit = {}) => {
        sent.push({ body, visit: visit as Visit });
    });
});

async function answer(at: number, how: (visit: Visit) => void): Promise<void> {
    const visit = sent[at]?.visit ?? {};
    how(visit);
    visit.onFinish?.({} as never);
    await Bun.sleep(1);
}

test('every task that did not get there is kept, and tried again under the same key', async () => {
    const added: string[] = [];
    const add = (key: string, title: string) =>
        addTask('1-1', 1, { key, title, status: 'todo' }, (name) => added.push(name));

    add('a', 'Milk');
    add('b', 'Eggs');
    add('c', 'Flour');
    await Bun.sleep(1);
    expect(listening.has('beforeunload')).toBe(true);

    await answer(0, (visit) => visit.onNetworkError?.(new Error('offline')));
    await answer(1, (visit) => visit.onNetworkError?.(new Error('offline')));
    await answer(2, (visit) => visit.onSuccess?.({ props: {} } as never));
    expect(added).toEqual(['Flour']);
    expect(readNew('1-1').map(({ title, problem }) => [title, Boolean(problem)])).toEqual([
        ['Milk', true],
        ['Eggs', true],
    ]);
    expect(readNew('2-1')).toEqual([]);

    add('a', 'Milk');
    add('b', 'Eggs');
    await Bun.sleep(1);
    expect(sent[3]?.body).toEqual({ title: 'Milk', status: 'todo', key: 'a' });
    await answer(3, (visit) => visit.onSuccess?.({ props: {} } as never));

    // Added before after all, but it says something else by now. Once more means one more...
    await answer(4, (visit) => visit.onError?.({ added: 'This was added already.' }));
    expect(readNew('1-1').map(({ key, title }) => [key === 'b', title])).toEqual([[false, 'Eggs']]);

    addTask('1-1', 1, readNew('1-1')[0] ?? { key: '', title: '', status: 'todo' }, () => {});
    await Bun.sleep(1);
    await answer(5, (visit) => visit.onSuccess?.({ props: {} } as never));
    expect(readNew('1-1')).toEqual([]);
    expect(listening.has('beforeunload')).toBe(false);
});

test('whoever pressed Back or Forward is taken the other way', () => {
    expect(stepsBetween(2, 3)).toBe(1);
    expect(stepsBetween(5, 3)).toBe(-2);
    expect(stepsBetween(undefined, undefined)).toBe(1);
});
