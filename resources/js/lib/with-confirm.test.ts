import { expect, test } from 'bun:test';

import { withConfirm } from '@/lib/with-confirm';

test('it’s done again after they showed that it’s them, as often as that’s asked', () => {
    const asked: (() => void)[] = [];
    const answers = ['confirm', 'confirm', 'done'];
    const done: string[] = [];

    withConfirm(
        (then) => asked.push(then),
        (ask) => {
            const answer = answers.shift() ?? '';
            done.push(answer);

            if (answer === 'confirm') {
                ask();
            }
        },
    );

    expect(done).toEqual(['confirm']);
    asked[0]?.();
    asked[1]?.();
    expect(done).toEqual(['confirm', 'confirm', 'done']);
    expect(asked).toHaveLength(2);
});
