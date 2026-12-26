import { expect, test } from 'bun:test';

const root = `${import.meta.dir}/../../..`;

/** The rules of `app.css` that keep a phone's screen still when a page reaches its end. */
function base(css: string): string {
    const start = css.indexOf('@layer base');

    return css.slice(start, css.indexOf('\n}', start));
}

test('the screen itself never pulls beyond the app, as it does in a browser', async () => {
    const css = base(await Bun.file(`${root}/resources/css/app.css`).text());

    expect(css).toMatch(/html,\s*body\s*\{\s*overscroll-behavior:\s*none;\s*\}/);
});

test('a page of the app fills the screen, so the screen itself does not scroll', async () => {
    const css = base(await Bun.file(`${root}/resources/css/app.css`).text());

    expect(css).toMatch(
        /html\[data-app-screen\],\s*html\[data-app-screen\] body\s*\{\s*overflow:\s*hidden;\s*\}/,
    );
});

/** Browsers look at everything again with each key someone types, once a rule asks what the page has in it. */
test('no rule asks what all of the page has in it', async () => {
    const folder = `${root}/resources/css`;
    const files = await Array.fromAsync(new Bun.Glob('*.css').scan(folder));
    const all = await Promise.all(files.map((file) => Bun.file(`${folder}/${file}`).text()));

    expect(files.length).toBeGreaterThan(4);
    const rules = all.join('\n').replaceAll(/\/\*[\s\S]*?\*\//g, '');

    expect(rules).not.toMatch(/(^|[\s,(])(html|body|:root)[^\s,{]*:has\(/);
});
