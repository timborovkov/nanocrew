import { expect, test } from 'bun:test';

import { behind, gapAt, neighbour } from '@/lib/order';

const ids = [5, 6, 7];

test('a message moves one place, unless it’s at the end already', () => {
    expect(neighbour(ids, 5, 'up')).toBeUndefined();
    expect(neighbour(ids, 6, 'up')).toBeNull();
    expect(neighbour(ids, 7, 'up')).toBe(5);
    expect(neighbour(ids, 5, 'down')).toBe(6);
    expect(neighbour(ids, 7, 'down')).toBeUndefined();
});

test('a dropped row lands between the rows around it', () => {
    expect(gapAt([10, 30, 50], 5)).toBe(0);
    expect(gapAt([10, 30, 50], 35)).toBe(2);
    expect(behind(ids, 7, 0)).toBeNull();
    expect(behind(ids, 7, 1)).toBe(5);
    expect(behind(ids, 5, 3)).toBe(7);
    // Where it was...
    expect(behind(ids, 6, 1)).toBeUndefined();
    expect(behind(ids, 6, 2)).toBeUndefined();
    // It went while it was dragged...
    expect(behind(ids, 9, 0)).toBeUndefined();
});
