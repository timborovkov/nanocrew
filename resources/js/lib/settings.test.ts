import { expect, test } from 'bun:test';

import { isSettings, isSettingsStart, pageAt, settingsFor } from './settings';

test('only whoever runs the install sees what counts for all of it', () => {
    const titles = (runsInstall: boolean) => settingsFor(runsInstall).map(({ title }) => title);

    expect(titles(true)).toContain('This install');
    expect(titles(false)).not.toContain('This install');
});

test('no heading stands above a single page', () => {
    for (const { title, pages } of settingsFor(true)) {
        expect(pages.length, title).toBeGreaterThan(1);
    }
});

test('a page stays chosen for everything in it', () => {
    expect(pageAt('/settings/search')?.label).toBe('Web search');
    expect(pageAt('/settings/connections/7?tool=2')?.label).toBe('Apps');
    expect(pageAt('/settings/skills/new')?.label).toBe('Skills');
    expect(pageAt('/settings')?.label).toBe('General');
    expect(pageAt('/settings/something')).toBeUndefined();
});

test('tells a page from what is further inside', () => {
    expect(pageAt('/settings')?.isInside).toBe(false);
    expect(pageAt('/settings/connections?nano=2')?.isInside).toBe(false);
    expect(pageAt('/settings/connections/7')?.isInside).toBe(true);
});

test('no page or name is there twice', () => {
    const pages = settingsFor(true).flatMap((group) => group.pages);

    expect(new Set(pages.map(({ href }) => href)).size).toBe(pages.length);
    expect(new Set(pages.map(({ label }) => label)).size).toBe(pages.length);
});

test('knows the settings from their address', () => {
    expect(isSettings('/settings')).toBe(true);
    expect(isSettings('/settings/usage?range=week')).toBe(true);
    expect(isSettings('/settingsx')).toBe(false);
    expect(isSettingsStart('/settings?x=1')).toBe(true);
    expect(isSettingsStart('/settings/general')).toBe(false);
});
