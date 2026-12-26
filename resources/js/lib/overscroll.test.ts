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
        /html:has\(\.app-screen\),\s*html:has\(\.app-screen\) body\s*\{\s*overflow:\s*hidden;\s*\}/,
    );
});
