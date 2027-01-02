import { expect, test } from 'bun:test';

import { redirectProblem, setUpOf, slackAppPage, stopsText } from '@/lib/registrars';
import type { App } from '@/lib/connections';
import type { Registrar } from '@/lib/registrars';

const registrar = (id: string): Registrar => ({ id, name: id, scopes: ['a', 'b'], ready: false });

test('redirectProblem tells where a company can’t send people back to', () => {
    const at = (id: string, origin: string) =>
        redirectProblem(registrar(id), `${origin}/settings/connections/callback`);

    expect(at('google', 'https://crew.example.com')).toBeNull();
    expect(at('google', 'http://localhost:8000')).toBeNull();
    expect(at('google', 'http://127.0.0.1:8000')).toBeNull();
    expect(at('google', 'http://crew.example.com')).toContain('https');
    expect(at('microsoft', 'http://crew.example.com')).toContain('https');
    expect(at('microsoft', 'http://localhost:8000')).toBeNull();
    expect(at('microsoft', 'http://127.0.0.1:8000')).toContain('localhost');
    expect(at('google', 'https://203.0.113.7')).toContain('IP address');
    expect(at('google', 'https://[2001:db8::1]')).toContain('IP address');
    expect(at('slack', 'https://203.0.113.7')).toBeNull();
});

test('slackAppPage fills in everything the app needs', () => {
    const page = new URL(slackAppPage(registrar('slack'), 'https://crew.example.com/back?a=1&b=2'));

    expect(page.host).toBe('api.slack.com');
    expect(JSON.parse(page.searchParams.get('manifest_json') ?? '')).toEqual({
        display_information: { name: 'Nanocrew' },
        oauth_config: {
            redirect_urls: ['https://crew.example.com/back?a=1&b=2'],
            scopes: { user: ['a', 'b'] },
        },
        settings: { is_mcp_enabled: true },
    });
});

test('stopsText says who loses what', () => {
    const app = { id: 1, registrar: 'google', name: 'Google', client_id: 'x' };

    expect(stopsText({ ...app, shared: true, connections: 0, people: 0 })).toBe(
        'No connection uses it.',
    );
    expect(stopsText({ ...app, shared: false, connections: 1, people: 1 })).toBe(
        '1 connection stops working until someone signs in again.',
    );
    expect(stopsText({ ...app, shared: true, connections: 3, people: 2 })).toBe(
        '3 connections of 2 people stop working until someone signs in again.',
    );
});

test('slackAppPage leaves out where to send people for an app that only makes a token', () => {
    const page = new URL(slackAppPage(registrar('slack')));
    expect(JSON.parse(page.searchParams.get('manifest_json') ?? '')).toMatchObject({
        oauth_config: { scopes: { user: ['a', 'b'] } },
    });
    expect(page.search).not.toContain('redirect_urls');
});

test('setUpOf only asks for a registered app where a token is no way in', () => {
    const app = { sign_in: 'oauth', registrar: 'slack', token_page: null } as App;
    const withToken = { ...app, token_page: 'https://slack.test' };
    const ready = [{ ...registrar('slack'), ready: true }];
    const missing = [{ ...registrar('slack'), ready: false }];

    expect(setUpOf(app, missing)).toBe('One-time set-up');
    expect(setUpOf(withToken, missing)).toBe('Needs a token');
    expect(setUpOf(withToken, ready)).toBeNull();
});
