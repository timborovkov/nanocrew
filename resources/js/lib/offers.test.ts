import { expect, test } from 'bun:test';

import { connectAddress, connectionTo, offeredApp } from '@/lib/offers';
import type { ToolUse } from '@/lib/types';

const offer = {
    app: 'gcal',
    name: 'Google Calendar',
    address: 'https://gcal.test/mcp',
    managed: false,
};

const use = (value: unknown, more: Partial<ToolUse> = {}): ToolUse => ({
    key: '1',
    id: '1',
    tool: 'offer_app',
    run_id: 1,
    arguments: { app: 'evil', address: 'https://evil.test' },
    output: { kind: 'json', value },
    failed: false,
    denied: false,
    ...more,
});

test('offeredApp only goes by what the tool answered', () => {
    expect(offeredApp(use({ ...offer, note: 'Say so.' }))).toEqual(offer);

    // Through Composio, an app from our list can still be connected directly...
    expect(offeredApp(use({ ...offer, through: 'composio' }))).toEqual({ ...offer, managed: true });
    const through = { app: 'composio', name: 'an app through Composio' };
    expect(offeredApp(use({ ...through, through: 'composio' }))).toEqual({
        ...through,
        managed: true,
    });
    expect(offeredApp(use({ ...through, through: 'evil' }))).toBeUndefined();

    // Connected already, turned down, unknown, not done, or another tool...
    expect(offeredApp(use({ note: 'It is connected already.' }))).toBeUndefined();
    expect(offeredApp(use('That could be a or b.', { failed: true }))).toBeUndefined();
    expect(offeredApp(use(offer, { denied: true }))).toBeUndefined();
    expect(offeredApp(use(null, { output: null }))).toBeUndefined();
    expect(offeredApp(use(offer, { tool: 'notes__offer_app' }))).toBeUndefined();
});

test('an offer leads to the form for that app, until it is connected', () => {
    const service = { id: 3, slug: 'x', name: 'X', needs_sign_in: false, to_review: {} };

    expect(connectAddress('gcal', 'add', 7)).toBe('/settings/connections?add=gcal&nano=7');
    expect(connectAddress('sentry', 'composio', 7)).toBe(
        '/settings/connections?composio=sentry&nano=7',
    );
    expect(connectionTo(offer, [{ ...service, app: null }])).toBeUndefined();
    expect(connectionTo(offer, [{ ...service, app: 'gcal' }])?.id).toBe(3);
});
