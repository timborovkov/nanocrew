import { expect, test } from 'bun:test';
import { readdirSync } from 'node:fs';

import { logoOf } from '@/lib/appLogos';

const root = `${import.meta.dir}/../../..`;

test('every logo there is belongs to an app, and is used', async () => {
    const apps = await Bun.file(`${root}/src/services/apps.rs`).text();
    const files = readdirSync(`${root}/public/apps`);

    expect(files.length).toBeGreaterThan(20);

    for (const file of files) {
        const id = file.replace('.svg', '');

        expect(apps).toContain(`"${id}"`);
        expect(logoOf(id)).toBe(`/apps/${file}`);
    }
});

test('an app without a logo has none', () => {
    expect(logoOf('slack')).toBeUndefined();
    expect(logoOf(null)).toBeUndefined();
});
