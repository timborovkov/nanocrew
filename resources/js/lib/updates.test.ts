import { afterEach, expect, test } from 'bun:test';

import { fakeBrowser } from '@/lib/browser.fake';
import { changeDraft, forgetDrafts } from '@/lib/drafts';
import { isDue, watchVersion } from '@/lib/updates';

let browser: ReturnType<typeof fakeBrowser> | undefined;

afterEach(() => {
    forgetDrafts();
    browser?.close();
});

test('a page loads a new version by itself once a minute at most', () => {
    expect(isDue(1_000_000, null)).toBe(true);
    expect(isDue(1_000_000, '990000')).toBe(false);
    expect(isDue(1_000_000, '900000')).toBe(true);
});

test('and only where nothing gets lost', async () => {
    browser = fakeBrowser();
    watchVersion();
    const { location, say } = browser;
    const update = async () => {
        say('location', { url: new URL(location.href), versionChange: true });
        await Bun.sleep(5);
    };

    changeDraft('/nanos/1', () => ({ text: 'Half a' }));
    await update();
    expect(location.reloads).toBe(0);

    changeDraft('/nanos/1', () => ({ text: '' }));
    await update();
    expect(location.reloads).toBe(1);

    // Just now, so it would go on and on...
    await update();
    expect(location.reloads).toBe(1);
});
