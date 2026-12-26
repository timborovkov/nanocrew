import { expect, test } from 'bun:test';

import { filesOf, moved, queueStatus } from '@/lib/queue';
import type { Queue, QueuedMessage } from '@/lib/types';

const queued = (id: number, ...files: string[]): QueuedMessage => ({
    id,
    text: `Message ${id}`,
    files: files.map((name) => ({ name, size: 1 })),
    reply_to: null,
});
const three = [queued(5), queued(6), queued(7)];

const queue: Queue = { is_busy: true, asker: null, paused: null, problem: null, messages: three };

test('says when messages go, or why they don’t', () => {
    const status = (paused: 'stopped' | 'failed' | null, count: number) =>
        queueStatus({ ...queue, paused, messages: three.slice(0, count) }, 'Pip');

    expect(status(null, 1)).toBe('Goes when Pip is done');
    expect(status(null, 3)).toBe('One by one, when Pip is done');
    expect(status('stopped', 3)).toBe('Paused after a stop');
    expect(status('failed', 1)).toBe('Paused after a problem');
    expect(queueStatus({ ...queue, asker: 'Rex' }, 'everyone')).toBe(
        'One by one, once you’ve answered Rex',
    );
    expect(queueStatus({ ...queue, paused: 'failed', problem: 'Rex is archived.' }, 'Pip')).toBe(
        'Rex is archived.',
    );
});

test('names one file and counts more', () => {
    expect(filesOf(queued(1))).toBeUndefined();
    expect(filesOf(queued(1, 'a.txt'))).toBe('a.txt');
    expect(filesOf(queued(1, 'a.txt', 'b.txt'))).toBe('2 files');
});

test('moving one keeps the others in order', () => {
    const order = (id: number, after: number | null) => moved(three, id, after).map(({ id }) => id);

    expect(order(7, null)).toEqual([7, 5, 6]);
    expect(order(5, 6)).toEqual([6, 5, 7]);
    expect(order(5, 7)).toEqual([6, 7, 5]);
});
