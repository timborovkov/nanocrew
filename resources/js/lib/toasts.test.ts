import { expect, test } from 'bun:test';

import { NOT_SAVED } from '@/lib/saves';
import { hush, orToast, readSaid, say } from '@/lib/toasts';

test('the last thing said takes the place of the one before, also with the same words', () => {
    say({ text: 'Archived Ada.' });
    const first = readSaid();

    say({ text: 'Archived Ada.' });
    expect(readSaid()).toMatchObject({ text: 'Archived Ada.' });
    expect(readSaid()?.id).not.toBe(first?.id);

    hush();
    expect(readSaid()).toBeUndefined();
});

test('a save by itself says why it failed', () => {
    expect(orToast.onNetworkError()).toBe(false);
    expect(readSaid()).toMatchObject({ text: NOT_SAVED, isProblem: true });

    orToast.onError({ mode: 'Pick one of these.' });
    expect(readSaid()?.text).toBe('Pick one of these.');

    orToast.onError({});
    expect(readSaid()?.text).toBe(NOT_SAVED);
});
