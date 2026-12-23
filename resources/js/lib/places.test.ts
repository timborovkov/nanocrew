import { describe, expect, test } from 'bun:test';

import { hasKey, keyText, switchWarning } from '@/lib/places';
import type { PlaceCard } from '@/lib/types';

const local: PlaceCard = {
    place: 'local',
    name: 'This machine',
    chosen: true,
    needs_key: false,
    key: { from: 'none' },
    problem: null,
    computers: 0,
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
        expect(warning).toContain('Files aren’t copied');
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
});
