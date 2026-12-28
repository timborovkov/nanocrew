import { expect, test } from 'bun:test';

import type { App } from '@/lib/connections';
import { costOfTrying, firstApps, placeOf, toDo } from '@/lib/setup';
import type { Connection, MainModel } from '@/lib/types';

test('a step knows its neighbours', () => {
    expect(placeOf('model', ['model', 'apps', 'nano'])).toEqual({
        number: 1,
        of: 3,
        before: undefined,
        after: 'apps',
    });
    expect(placeOf('nano', ['model', 'apps', 'nano'])).toEqual({
        number: 3,
        of: 3,
        before: 'apps',
        after: undefined,
    });
    // It was left out meanwhile...
    expect(placeOf('model', ['apps', 'nano']).number).toBe(1);
});

test('only what’s still open is listed', () => {
    const setup = { has_model: true, has_nano: false, has_app: false };

    expect(toDo(setup, false).map(({ label }) => label)).toEqual([
        'Hire a nano',
        'Connect an app',
        'Put it on your phone',
    ]);
    expect(toDo({ ...setup, has_nano: true, has_app: true }, true)).toEqual([]);
});

function app(id: string, more: Partial<App> = {}): App {
    return {
        id,
        name: id,
        category: 'Files',
        about: '',
        address: `https://${id}.test/mcp`,
        read_only: null,
        sign_in: 'oauth',
        token_page: null,
        key_about: null,
        key_api: null,
        registrar: null,
        also: [],
        ...more,
    };
}

test('the first apps are known, easy to connect, and not there yet', () => {
    const apps = [
        app('sentry'),
        app('linear'),
        app('gmail', { registrar: 'google' }),
        app('notion'),
    ];
    const google = { id: 'google', name: 'Google', scopes: [], ready: false };
    const ids = (ready: boolean, connected: string[] = []) =>
        firstApps(
            apps,
            [{ ...google, ready }],
            connected.map((id) => ({ address: `https://${id}.test/mcp` })),
        ).map(({ id }) => id);

    expect(ids(false)).toEqual(['notion', 'linear']);
    expect(ids(true)).toEqual(['gmail', 'notion', 'linear']);
    expect(ids(false, ['notion'])).toEqual(['linear']);
});

test('trying a model says what it takes', () => {
    const mainModel: MainModel = {
        connection_id: 1,
        name: 'gpt',
        server: null,
        server_is_closed: false,
        effort: null,
    };
    const plan = { id: 1, provider: 'chat_gpt' } as Connection;

    expect(costOfTrying(mainModel, [plan])).toContain('ChatGPT plan');
    expect(costOfTrying({ ...mainModel, connection_id: null }, [plan])).toContain('charge');
});
