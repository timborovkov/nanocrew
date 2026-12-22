import { expect, test } from 'bun:test';

import { messageProblem } from '@/lib/message';

test('finds what is wrong with a message', () => {
    expect(messageProblem({ message: 'Write something.' })).toBe('Write something.');
    expect(messageProblem({ 'files.0': 'Too big.' })).toBe('Too big.');
    expect(messageProblem({ name: 'Pick a name.' })).toBeUndefined();
});
