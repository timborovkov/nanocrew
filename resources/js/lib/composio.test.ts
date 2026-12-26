import { expect, test } from 'bun:test';

import { askedOfComposio, COMPOSIO, managedOf } from '@/lib/composio';

test('only an app that needs a set-up here has one at Composio', () => {
    expect(managedOf({ id: 'google-drive', name: 'Google Drive' })).toEqual({
        id: 'googledrive',
        name: 'Google Drive',
    });
    expect(managedOf({ id: 'linear', name: 'Linear' })).toBeUndefined();
    expect(managedOf()).toBeUndefined();
});

test('a link only has Composio searched for an app in our list', () => {
    const apps = [{ ...COMPOSIO, id: 'sentry', name: 'Sentry' }];
    const asked = (query: string) => askedOfComposio(apps, `/settings/connections${query}`);

    expect(asked('?composio=sentry&nano=7')).toBe('Sentry');
    expect(asked('?composio=composio')).toBe('');
    expect(asked('?composio=something+private')).toBe('');
    expect(asked('?add=sentry')).toBeNull();
});
