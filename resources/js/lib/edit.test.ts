import { describe, expect, test } from 'bun:test';

import { afterSave, isChanged, isStale, type } from '@/lib/edit';

describe('editing text that can change underneath', () => {
    test('what it started from stays the same while typing', () => {
        const edit = type(type(null, 'old', 'old!'), 'newer', 'old!!');

        expect(edit).toEqual({ text: 'old!!', from: 'old' });
        expect(isStale(edit, 'newer')).toBe(true);
        expect(isStale(edit, 'old')).toBe(false);
    });

    test('the same text from both sides is no conflict', () => {
        expect(isStale({ text: 'new ', from: 'old' }, 'new')).toBe(false);
    });

    test('spaces at the ends are no change', () => {
        expect(isChanged({ text: 'old ', from: 'old' })).toBe(false);
    });

    test('text typed during a save is kept', () => {
        expect(afterSave({ text: 'one two', from: '' }, 'one ')).toEqual({
            text: 'one two',
            from: 'one',
        });
        expect(afterSave({ text: 'one', from: '' }, 'one')).toBeNull();
    });
});
