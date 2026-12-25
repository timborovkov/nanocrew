import { afterEach, beforeEach, expect, test } from 'bun:test';

import { fakeBrowser } from '@/lib/browser.fake';
import { sidebar } from '@/lib/folding';

let browser: ReturnType<typeof fakeBrowser>;

beforeEach(() => {
    browser = fakeBrowser();
});

afterEach(() => {
    browser.close();
});

test('the sidebar is there until someone folds it, and stays as they left it', () => {
    let changes = 0;
    const stop = sidebar.subscribe(() => (changes += 1));

    expect(sidebar.read()).toBe(false);
    sidebar.fold(true);
    expect(sidebar.read()).toBe(true);
    expect(localStorage.getItem('sidebar')).toBe('folded');
    sidebar.fold(false);
    expect(sidebar.read()).toBe(false);
    expect(changes).toBe(2);

    stop();
});
