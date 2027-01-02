import { afterEach, beforeEach, describe, expect, test } from 'bun:test';

import { fakeBrowser } from '@/lib/browser.fake';
import { watchWork } from '@/lib/busy';
import { changeDraft, forgetDrafts } from '@/lib/drafts';
import { isSharing, sharesAreFor } from '@/lib/share';
import { startWorker } from '@/lib/worker';

let browser: ReturnType<typeof fakeBrowser>;

/** A page of the installed app on Android, unless it says otherwise. */
function open(options: Parameters<typeof fakeBrowser>[0] = {}, person = '1') {
    browser = fakeBrowser({ media: ['standalone'], ...options });
    startWorker();
    sharesAreFor(person);

    return browser;
}

beforeEach(() => {
    sharesAreFor('');
    forgetDrafts();
});

afterEach(() => {
    sharesAreFor('');
    forgetDrafts();
    browser.close();
});

const share = { share: { id: 'a', text: 'Read this', files: [] } };

describe('something shared', () => {
    test('is taken by the installed app, which asks for a chat', () => {
        const { ask, visit } = open();

        expect(ask('takes')).toEqual({ person: '1', shares: [] });
        expect(ask(share)).toBe('taken');
        expect(isSharing()).toBe(true);
        expect(visit).toHaveBeenCalledWith('/share');
    });

    test.each([
        ['a guest', {}, ''],
        ['a tab', { media: [] }, '1'],
        ['an app on a computer', { agent: 'Windows NT 10.0' }, '1'],
    ])('is not taken by %s', (_, options, person) => {
        const { ask } = open(options, person);

        expect(ask('takes')).toBe(false);
        expect(ask(share)).toBe('no');
        expect(isSharing()).toBe(false);
    });

    test('takes nobody away from what they are doing', () => {
        const busy = [
            () => browser.parts.set('[role=dialog], [role=alertdialog]', {}),
            () => browser.parts.set('aside, [role=menu], [role=listbox]', {}),
            () => changeDraft('/nanos/1', () => ({ text: 'Half a' })),
        ];

        for (const start of busy) {
            const { ask, visit } = open();
            start();

            expect(ask(share)).toBe('taken');
            expect(isSharing()).toBe(true);
            expect(visit).not.toHaveBeenCalled();

            sharesAreFor('');
            forgetDrafts();
            browser.close();
        }

        open();
    });

    test('stays on the page that asks', () => {
        const { ask, visit } = open({ path: '/share' });

        expect(ask(share)).toBe('taken');
        expect(visit).not.toHaveBeenCalled();
    });

    test('goes to the worker again before a visit, but not each time the page asks for news', () => {
        const { ask, say, told } = open();
        ask(share);

        say('before', { visit: { async: true } });
        expect(JSON.stringify(told)).not.toContain('keep');
        say('before', { visit: { async: false } });
        expect(told.at(-1)).toMatchObject({ keep: [{ id: 'a' }] });
    });

    test('goes to the worker again when the page is on its way out', () => {
        const { ask, told, window } = open();
        ask(share);
        window.dispatchEvent(new Event('pagehide'));

        expect(told.at(-1)).toMatchObject({ keep: [{ id: 'a' }] });
    });
});

describe('a notification', () => {
    const url = 'https://nanocrew.test/nanos/2';

    test('opens its page', () => {
        const { ask, visit } = open();

        expect(ask('where')).toEqual({
            href: 'https://nanocrew.test/nanos/1',
            isFree: true,
            isArtifact: false,
        });
        expect(ask({ open: url })).toBe('going');
        expect(visit).toHaveBeenCalledWith(url);
    });

    test('leaves the page alone that has it', () => {
        const { ask, visit } = open({ path: '/nanos/2' });

        ask({ open: url });
        expect(visit).not.toHaveBeenCalled();
    });

    test('waits while something is being saved or filled in', () => {
        const { ask, visit, say } = open();
        watchWork();

        say('start', { visit: { method: 'post' } });
        expect(ask('where')).toMatchObject({ isFree: false });
        ask({ open: url });
        expect(visit).not.toHaveBeenCalled();

        say('finish', { visit: { method: 'post' } });
        browser.parts.set('[role=dialog], [role=alertdialog]', {});
        ask({ open: url });
        expect(visit).not.toHaveBeenCalled();
    });
});
