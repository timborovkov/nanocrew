import { expect, test } from 'bun:test';

import { newApi, whatItOffers } from './apis';
import type { ApiPreview } from './apis';

const PREVIEW: ApiPreview = {
    title: 'Pets',
    address: 'https://api.example.com',
    elsewhere: null,
    sign_in: 'none',
    header_name: null,
    advice: null,
    reads: 0,
    changes: 0,
    unusable: 0,
    left_out: 0,
};

test('a new API stays for the nano it was started from', () => {
    expect(newApi('/settings/connections')).toBe('/settings/connections/apis/new');
    expect(newApi('/settings/connections?nano=7&add=x')).toBe(
        '/settings/connections/apis/new?nano=7',
    );
});

test('only what an API has is told', () => {
    expect(whatItOffers({ ...PREVIEW, reads: 1 })).toEqual(['1 tool reads something']);
    expect(whatItOffers({ ...PREVIEW, reads: 2, changes: 3, unusable: 1, left_out: 5 })).toEqual([
        '2 tools read something',
        '3 tools change something',
        '1 can’t be used, and the next page says why',
        '5 more don’t fit, because an API can have 200 tools here',
    ]);
});
