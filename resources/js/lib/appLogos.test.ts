import { expect, test } from 'bun:test';
import { readdirSync } from 'node:fs';

import { logoOf } from '@/lib/appLogos';

const root = `${import.meta.dir}/../../..`;

test('every app has a logo', async () => {
    const apps = await Bun.file(`${root}/src/services/apps.rs`).text();
    const ids = [...apps.matchAll(/App::new\(\n\s+"([\w-]+)"/g)].map(([, id]) => id);

    expect(ids.length).toBeGreaterThan(30);
    expect(ids.filter((id) => !logoOf(id))).toEqual([]);
});

test('every logo there is, is used', () => {
    const files = readdirSync(`${root}/public/apps`);

    expect(files.length).toBeGreaterThan(20);

    for (const file of files) {
        expect(logoOf(file.replace('.svg', ''))).toBe(`/apps/${file}`);
    }
});

test('an app goes by what Composio calls it too', () => {
    expect(logoOf('googlecalendar')).toBe('/apps/google-calendar.svg');
    expect(logoOf('one_drive')).toBe('/apps/onedrive.svg');
});

test('an app without a logo has none', () => {
    expect(logoOf('unheard-of')).toBeUndefined();
    expect(logoOf(null)).toBeUndefined();
});
