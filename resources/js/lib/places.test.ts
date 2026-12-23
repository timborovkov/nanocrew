import { describe, expect, test } from 'bun:test';

import { filesText, hasKey, keyText, removeWarning, switchWarning, whose } from '@/lib/places';
import type { PlaceCard } from '@/lib/types';

const local: PlaceCard = {
    place: 'local',
    name: 'This machine',
    chosen: true,
    needs_key: false,
    key: { from: 'none' },
    problem: null,
    computers: 0,
    files: null,
    others: 0,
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

test('the owner hears whose computers they are', () => {
    expect(whose({ ...local, computers: 2 })).toBe('');
    expect(whose({ ...local, computers: 1, others: 1 })).toContain('It belongs');
    expect(whose({ ...local, computers: 3, others: 1 })).toContain('1 of them belongs');
    expect(whose({ ...local, computers: 3, others: 3 })).toContain('3 of them belong');
    expect(switchWarning({ ...local, computers: 3, others: 2 }, railway)).toContain('2 of them');
});

test('only a place that needs a key can lack one', () => {
    expect(hasKey(local)).toBe(true);
    expect(keyText(local)).toBe('');
    expect(hasKey(railway)).toBe(false);
    expect(hasKey({ ...railway, key: { from: 'server' } })).toBe(true);
    expect(
        keyText({ ...railway, key: { from: 'settings', hint: 'wxyz', also_server: false } }),
    ).toBe('Key ending in wxyz');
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
