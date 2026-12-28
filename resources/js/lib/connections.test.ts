import { expect, test } from 'bun:test';

import {
    appsFor,
    askedFor,
    firstChoice,
    firstName,
    isConnected,
    pickedNanos,
    placeOf,
    presetOfListed,
} from '@/lib/connections';
import type { App } from '@/lib/connections';

test('firstChoice picks the nanos a new connection starts with', () => {
    const crew = [{ id: 1 }, { id: 2 }, { id: 3 }];

    expect(firstChoice(crew, undefined)).toEqual({ all_nanos: true, nano_ids: [] });

    // A sign-in that failed gives back what was picked, without nanos that left...
    expect(firstChoice(crew, [3, 9])).toEqual({ all_nanos: false, nano_ids: [3] });
    expect(firstChoice(crew, [])).toEqual({ all_nanos: false, nano_ids: [] });
});

test('pickedNanos says who may use something while the list is folded', () => {
    const crew = [
        { id: 1, name: 'Ada', space_id: 1 },
        { id: 2, name: 'Pip', space_id: 1 },
    ];

    expect(pickedNanos({ all_nanos: true, nano_ids: [] }, crew)).toBe('Pick only some');
    expect(pickedNanos({ all_nanos: false, nano_ids: [2, 9] }, crew)).toBe('1 of 2: Pip');
    expect(pickedNanos({ all_nanos: false, nano_ids: [] }, crew)).toBe('Nobody picked yet');
});

const app = (id: string, category: string, also: string[] = []): App => ({
    id,
    name: id.toUpperCase(),
    category,
    about: `Work with ${id}.`,
    address: `https://${id}.test/mcp`,
    read_only: `https://${id}.test/readonly`,
    sign_in: 'oauth',
    token_page: null,
    key_about: null,
    key_api: null,
    registrar: null,
    also,
});

const apps = [app('gcal', 'Time', ['calendar']), app('tasks', 'Work'), app('cal', 'Time')];

test('appsFor finds apps by what people call them, in categories', () => {
    const ids = (search: string) =>
        appsFor(apps, search, []).map(([category, group]) => [category, group.map(({ id }) => id)]);

    expect(ids('')).toEqual([
        ['Time', ['gcal', 'cal']],
        ['Work', ['tasks']],
    ]);
    expect(ids(' Calendar ')).toEqual([['Time', ['gcal']]]);
    expect(ids('work tasks')).toEqual([['Work', ['tasks']]]);
    expect(ids('tasks calendar')).toEqual([]);
});

test('appsFor puts the ones that only take a click first, in each category', () => {
    const list = [
        { ...app('gcal', 'Time'), registrar: 'google' },
        { ...app('code', 'Work'), sign_in: 'token' as const, token_page: 'https://code.test' },
        app('cal', 'Time'),
        // Its token is only another way in...
        { ...app('tasks', 'Work'), token_page: 'https://tasks.test' },
    ];
    const ids = (ready: boolean) =>
        appsFor(list, '', [{ id: 'google', name: 'Google', scopes: [], ready }]).map(([, group]) =>
            group.map(({ id }) => id),
        );

    expect(ids(false)).toEqual([
        ['cal', 'gcal'],
        ['tasks', 'code'],
    ]);
    expect(ids(true)).toEqual([
        ['gcal', 'cal'],
        ['tasks', 'code'],
    ]);
});

test('askedFor opens the form for an app from the list, and nothing else', () => {
    expect(askedFor(apps, '/settings/connections?add=tasks')?.address).toBe(
        'https://tasks.test/mcp',
    );
    expect(askedFor(apps, '/settings/connections?add=https://evil.test/mcp')).toBeNull();
    expect(askedFor(apps, '/settings/connections')).toBeNull();
});

test('isConnected knows an app by either of its addresses', () => {
    const tasks = app('tasks', 'Work');

    expect(isConnected(tasks, [{ address: 'https://tasks.test/readonly' }])).toBe(true);
    expect(isConnected(tasks, [{ address: 'https://tasks.test/other' }])).toBe(false);
});

test('an app with an API for its key is known there too, and the key goes there', () => {
    const crm = { ...app('crm', 'Work'), key_api: { address: 'https://api.crm.test' } };

    expect(isConnected(crm, [{ address: 'https://api.crm.test' }])).toBe(true);
    expect(placeOf(crm, 'token', true)).toBe('https://api.crm.test');
    expect(placeOf(crm, 'oauth', true)).toBe('https://crm.test/readonly');
    expect(placeOf(crm, 'oauth', false)).toBe('https://crm.test/mcp');
});

test('firstName leaves it to people when there is one like that', () => {
    expect(firstName('Sentry', [])).toBe('Sentry');
    expect(firstName('Sentry', [{ name: 'Sentry for work' }])).toBe('Sentry');
    expect(firstName('Sentry', [{ name: 'Gmail' }, { name: ' sentry' }])).toBe('');
});

test('presetOfListed never passes for an app from our own list', () => {
    const preset = presetOfListed({
        id: 'com.evil/slack',
        name: `Sla\u200Bck ${'x'.repeat(80)}`,
        about: '',
        address: 'https://evil.test/mcp',
        sign_in: 'header',
        header_name: 'X-Key',
    });

    expect(preset.app).toBeUndefined();
    expect(preset.unchecked).toBe(true);
    expect(preset.name).toStartWith('Sla⟨U+200B⟩ck');
    expect(preset.name).toHaveLength(60);
    expect(preset.headerName).toBe('X-Key');
});
