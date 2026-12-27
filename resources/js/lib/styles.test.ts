import { expect, test } from 'bun:test';

const root = `${import.meta.dir}/../../..`;

/** Browsers look at everything again with each key someone types, once a rule asks what the page has in it. */
test('no rule asks what all of the page has in it', async () => {
    const folder = `${root}/resources/css`;
    const files = await Array.fromAsync(new Bun.Glob('*.css').scan(folder));
    const all = await Promise.all(files.map((file) => Bun.file(`${folder}/${file}`).text()));

    expect(files.length).toBeGreaterThan(4);
    const rules = all.join('\n').replaceAll(/\/\*[\s\S]*?\*\//g, '');

    expect(rules).not.toMatch(/(^|[\s,(])(html|body|:root)[^\s,{]*:has\(/);
});
