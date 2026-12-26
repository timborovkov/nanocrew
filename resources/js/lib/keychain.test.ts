import { expect, test } from 'bun:test';

import { loginName, siteName, siteOf, whoMayUse } from '@/lib/keychain';
import type { SavedLogin } from '@/lib/keychain';

const login: SavedLogin = {
    id: 1,
    site: 'https://example.com',
    username: 'ada',
    has_code_key: false,
    all_nanos: false,
    nano_ids: [],
    asks: true,
};
const nanos = [
    { id: 1, name: 'Pip', space_id: 1 },
    { id: 2, name: 'Mo', space_id: 1 },
];

test('a site is read from any address on it', () => {
    expect(siteOf('X.com/login')).toBe('https://x.com');
    expect(siteOf('http://nas.local/a')).toBe('http://nas.local');
    expect(siteOf('file:///etc')).toBeUndefined();
    expect(siteOf('')).toBeUndefined();
});

test('only plain http is spelled out', () => {
    expect(siteName('https://x.com')).toBe('x.com');
    expect(siteName('http://nas.local')).toBe('http://nas.local');
});

test('a card names the login', () => {
    expect(loginName({ site: 'https://x.com', username: 'ada' })).toBe('x.com, as ada');
    expect(loginName({ site: 'https://x.com', username: '' })).toBe('x.com');
});

test('it says who may use a login', () => {
    expect(whoMayUse(login, nanos)).toBe('No nano may use it yet');
    expect(whoMayUse({ ...login, nano_ids: [2, 1] }, nanos)).toBe(
        'For Pip, Mo, you say yes each time',
    );
    expect(whoMayUse({ ...login, all_nanos: true, asks: false }, nanos)).toBe(
        'For all your nanos, without asking',
    );
});
