import { expect, test } from 'bun:test';

import { isSettings, isSettingsStart, sectionsAt, settingsFor, tabAt } from './settings';

test('only whoever runs the install sees what counts for all of it', () => {
    const titles = (runsInstall: boolean) => settingsFor(runsInstall).map(({ title }) => title);

    expect(titles(true)).toContain('This install');
    expect(titles(false)).not.toContain('This install');
});

test('a tab stays chosen for everything in it', () => {
    expect(tabAt('/settings/search')?.label).toBe('Apps');
    expect(tabAt('/settings/connections/7?tool=2')?.label).toBe('Apps');
    expect(tabAt('/settings/skills/new')?.label).toBe('Skills');
    expect(tabAt('/settings')?.label).toBe('General');
    expect(tabAt('/settings/something')).toBeUndefined();
});

test('its sections show on their own pages, and not further inside', () => {
    const open = (url: string) => sectionsAt(url).find(({ isOpen }) => isOpen)?.label;

    expect(open('/settings/voice')).toBe('Voice');
    expect(open('/settings/connections?nano=2')).toBe('Apps');
    expect(sectionsAt('/settings/connections/7')).toEqual([]);
    expect(sectionsAt('/settings/usage')).toEqual([]);
});

test('no page is in two places', () => {
    const all = settingsFor(true).flatMap(({ tabs }) => tabs.flatMap(({ sections }) => sections));

    expect(new Set(all.map(({ href }) => href)).size).toBe(all.length);
});

test('knows the settings from their address', () => {
    expect(isSettings('/settings')).toBe(true);
    expect(isSettings('/settings/usage?range=week')).toBe(true);
    expect(isSettings('/settingsx')).toBe(false);
    expect(isSettingsStart('/settings?x=1')).toBe(true);
    expect(isSettingsStart('/settings/general')).toBe(false);
});
