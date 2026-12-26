import { expect, test } from 'bun:test';

import { askedOfComposio, categoriesOf, lookIn, managedOf } from '@/lib/composio';
import type { App } from '@/lib/connections';

test('only an app that needs a set-up here has one at Composio', () => {
    expect(managedOf({ id: 'google-drive', name: 'Google Drive' })).toEqual({
        id: 'googledrive',
        name: 'Google Drive',
    });
    expect(managedOf({ id: 'linear', name: 'Linear' })).toBeUndefined();
    expect(managedOf()).toBeUndefined();
});

test('a link only has Composio searched for an app in our list', () => {
    const apps = [{ id: 'sentry', name: 'Sentry' } as App];
    const asked = (query: string) => askedOfComposio(apps, `/settings/connections${query}`);

    expect(asked('?composio=sentry&nano=7')).toBe('Sentry');
    expect(asked('?composio=composio')).toBe('');
    expect(asked('?composio=something+private')).toBe('');
    expect(asked('?add=sentry')).toBeNull();
});

const managed = (id: string, about: string, categories: string[]) => ({
    id,
    name: id,
    about,
    tools: 1,
    categories,
});
const library = [
    managed('hubspot', 'Mail your customers', ['crm']),
    managed('gmail', 'Read and send', ['email', 'Email']),
    managed('mailchimp', 'Newsletters', ['email', 'marketing', '']),
];

test('each category says how many apps it has', () => {
    expect(categoriesOf(library)).toEqual([
        { name: 'Crm', count: 1 },
        { name: 'Email', count: 2 },
        { name: 'Marketing', count: 1 },
    ]);
});

test('a search has the apps with that name first, and keeps to the category', () => {
    const ids = (search: string, category = '') =>
        lookIn(library, search, category).map(({ id }) => id);

    expect(ids('')).toEqual(['hubspot', 'gmail', 'mailchimp']);
    expect(ids(' Mail ')).toEqual(['gmail', 'mailchimp', 'hubspot']);
    expect(ids('mail', 'Email')).toEqual(['gmail', 'mailchimp']);
    expect(ids('mail customers')).toEqual(['hubspot']);
    expect(ids('nothing')).toEqual([]);
});
