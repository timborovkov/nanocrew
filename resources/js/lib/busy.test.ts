import { afterEach, describe, expect, test } from 'bun:test';

import { mayLeave, mayReload } from '@/lib/busy';
import { changeDraft, forgetDrafts } from '@/lib/drafts';
import { pick } from '@/lib/files';

const work = (more = {}) => ({
    path: '/nanos/1',
    dialog: false,
    panel: false,
    running: 0,
    ...more,
});

afterEach(forgetDrafts);

describe('loading the page again', () => {
    test('is fine in a chat where nothing is going on', () => {
        expect(mayReload(work())).toBe(true);
        expect(mayReload(work({ path: '/groups/2' }))).toBe(true);
        expect(mayReload(work({ touched: '/settings/space' }))).toBe(true);
    });

    test.each(['/', '/share', '/settings/space', '/nanos/new', '/pages/1', '/nanos/1/files'])(
        'waits for them on %s',
        (path) => expect(mayReload(work({ path }))).toBe(false),
    );

    test.each([{ touched: '/nanos/1' }, { dialog: true }, { panel: true }, { running: 1 }])(
        'waits in a chat with %p',
        (more) => expect(mayReload(work(more))).toBe(false),
    );

    test('waits for a message, and for files in any chat', () => {
        changeDraft('/nanos/1', () => ({ text: 'Half a' }));
        expect(mayReload(work())).toBe(false);
        expect(mayReload(work({ path: '/nanos/2' }))).toBe(true);

        changeDraft('/nanos/3', () => ({ picks: [pick(new File(['x'], 'a.txt'))] }));
        expect(mayReload(work({ path: '/nanos/2' }))).toBe(false);
    });
});

describe('going to another page', () => {
    test('is fine with words in a chat or an open panel', () => {
        changeDraft('/nanos/1', () => ({ text: 'Half a' }));
        expect(mayLeave(work({ panel: true }))).toBe(true);
        expect(mayLeave(work({ path: '/settings/models' }))).toBe(true);
    });

    test('waits for a form, a dialog and what is being saved', () => {
        const path = '/settings/models';

        expect(mayLeave(work({ path, touched: path }))).toBe(false);
        expect(mayLeave(work({ dialog: true }))).toBe(false);
        expect(mayLeave(work({ running: 1 }))).toBe(false);
    });

    test('waits for picked files, unless those stay', () => {
        changeDraft('/nanos/1', () => ({ picks: [pick(new File(['x'], 'a.txt'))] }));
        expect(mayLeave(work())).toBe(false);
        expect(mayLeave(work(), true)).toBe(true);
    });
});
