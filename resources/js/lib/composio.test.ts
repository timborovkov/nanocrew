import { expect, test } from 'bun:test';

import { managedOf } from '@/lib/composio';

test('only an app that needs a set-up here has one at Composio', () => {
    expect(managedOf({ id: 'google-drive', name: 'Google Drive' })).toEqual({
        id: 'googledrive',
        name: 'Google Drive',
    });
    expect(managedOf({ id: 'linear', name: 'Linear' })).toBeUndefined();
    expect(managedOf()).toBeUndefined();
});
