import { expect, test } from 'bun:test';

import { connectAddress, connectionTo, offeredApp } from '@/lib/offers';
import type { ToolUse } from '@/lib/types';

const offer = { app: 'gcal', name: 'Google Calendar', address: 'https://gcal.test/mcp' };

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

    // Composio is in between, so there's no address of the app...
    const through = { app: 'sentry', name: 'Sentry through Composio' };
    expect(offeredApp(use({ ...through, through: 'composio' }))).toEqual(through);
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

    expect(connectAddress(offer, 7)).toBe('/settings/connections?add=gcal&nano=7');
    expect(connectAddress({ app: 'sentry', name: 'Sentry' }, 7)).toBe(
        '/settings/connections?composio=sentry&nano=7',
    );
    expect(connectionTo(offer, [{ ...service, app: null }])).toBeUndefined();
    expect(connectionTo(offer, [{ ...service, app: 'gcal' }])?.id).toBe(3);
});
