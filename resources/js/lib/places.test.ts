import { describe, expect, test } from 'bun:test';

import { filesText, hasKey, keyText, removeWarning, switchWarning } from '@/lib/places';
import type { PlaceCard } from '@/lib/types';

const local: PlaceCard = {
    place: 'local',
    name: 'This machine',
    chosen: true,
    needs_key: false,
    key: { from: 'none' },
    setting_up: false,
    problem: null,
    computers: 0,
    files: null,
};
const railway: PlaceCard = {
    ...local,
    place: 'railway',
    name: 'Railway',
    chosen: false,
    needs_key: true,
};

describe('switchWarning', () => {
    test('says that files stay behind', () => {
        const warning = switchWarning({ ...local, computers: 2 }, railway);

        expect(warning).toContain('empty computer');
        expect(warning).toContain('Files aren’t copied by themselves');
    });

    test('says that old computers come back', () => {
        expect(switchWarning(local, { ...railway, computers: 1 })).toContain('go back to');
    });

    test('mentions no files when there are none', () => {
        expect(switchWarning(local, railway)).toBe('Every nano starts with an empty computer.');
    });
});

test('only a place that needs a key can lack one', () => {
    expect(hasKey(local)).toBe(true);
    expect(keyText(local)).toBe('');
    expect(hasKey(railway)).toBe(false);
    expect(hasKey({ ...railway, key: { from: 'server' } })).toBe(true);
    expect(
        keyText({ ...railway, key: { from: 'settings', hint: 'wxyz', also_server: false } }),
    ).toBe('Key ending in wxyz');
    expect(keyText({ ...railway, setting_up: true })).toContain('few minutes');
});

test('says how far the files are', () => {
    const files = { waiting: 0, moving: 0, done: 0, problem: null };

    expect(filesText(railway)).toBe('');
    expect(filesText({ ...railway, files })).toBe('');
    expect(filesText({ ...railway, files: { ...files, moving: 2, done: 1 } })).toBe(
        'Bringing files over: 1 of 3 done.',
    );
    expect(filesText({ ...railway, files: { ...files, done: 2 } })).toBe(
        'Files brought over from all.',
    );
    expect(
        filesText({ ...railway, files: { ...files, waiting: 1, done: 1, problem: 'Why.' } }),
    ).toBe('Files brought over from 1 of 2. Why.');
});

test('warns about files that would be lost', () => {
    const files = { waiting: 1, moving: 0, done: 0, problem: null };

    expect(removeWarning({ ...railway, files })).toContain('weren’t brought over');
    expect(removeWarning({ ...railway, files: { ...files, waiting: 0 } })).not.toContain('weren’t');
});
