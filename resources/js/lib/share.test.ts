import { afterEach, beforeEach, describe, expect, spyOn, test } from 'bun:test';

import { fakeBrowser } from '@/lib/browser.fake';
import { mayReload } from '@/lib/busy';
import { changeDraft, FILES_GONE, forgetDrafts, readDraft } from '@/lib/drafts';
import { fill, leave } from '@/lib/message';
import {
    chooseAgain,
    chooseChat,
    drop,
    handOver,
    isSharing,
    lookForShares,
    readSharing,
    receive,
    remove,
    resumeSharing,
    shareAgain,
    sharesAreFor,
    takeFor,
    taker,
} from '@/lib/share';

let browser: ReturnType<typeof fakeBrowser>;

beforeEach(() => {
    browser = fakeBrowser();
    sharesAreFor('1');
});

afterEach(() => {
    sharesAreFor('');
    forgetDrafts();
    browser.close();
});

const file = (name: string, bytes = 1) => new File([new Uint8Array(bytes)], name);
const names = (chat: string) => readDraft(chat).picks.map((picked) => picked.file.name);
const share = (id: string, text = id, files: File[] = []) => ({ id, text, files });

const choose = (chat: string) =>
    chooseChat(
        chat,
        readSharing().shares.map(({ id }) => id),
    );
const texts = () => readSharing().shares.map(({ text }) => text);

/** Give it to a chat that's open, and wait for its files. */
async function put(chat: string, text: string, files: File[] = []) {
    receive([share(crypto.randomUUID(), text, files)]);
    choose(chat);
    fill(chat, () => true);
    await Bun.sleep(5);
}

/** A photo that takes a while to be made smaller. */
function slowPhoto() {
    let finish: () => void = () => undefined;
    const waits = new Promise<void>((resolve) => {
        finish = resolve;
    });
    const photo = new File(['photo'], 'photo.png', { type: 'image/png' });
    spyOn(photo, 'slice').mockImplementation(() => {
        const start = new Blob(['acTL']);
        spyOn(start, 'arrayBuffer').mockImplementation(async () => {
            await waits;

            return new ArrayBuffer(8);
        });

        return start;
    });

    return {
        photo,
        finish: async () => {
            finish();
            await Bun.sleep(5);
        },
    };
}

describe('a chat', () => {
    test('gets it after what was typed, and nothing is sent', async () => {
        await put('/nanos/1', 'Look at this');
        await put('/nanos/1', 'https://example.com', [file('a.txt')]);

        const { text, sending, preparing } = readDraft('/nanos/1');

        expect(text).toBe('Look at this\nhttps://example.com');
        expect(names('/nanos/1')).toEqual(['a.txt']);
        expect([sending, preparing]).toEqual([undefined, 0]);
    });

    test('takes no more files than fit, with those it has', async () => {
        await put('/nanos/2', '', [
            file('big', 10 * 1024 * 1024 + 1),
            ...['a', 'b', 'c'].map((name) => file(name)),
        ]);
        expect(readDraft('/nanos/2').problem).toBeDefined();
        await put('/nanos/2', '', [file('d'), file('e')]);

        expect(names('/nanos/2')).toEqual(['a', 'b', 'c', 'd']);
    });

    test('still says that other files are gone', async () => {
        changeDraft('/nanos/4', () => ({ problem: FILES_GONE }));
        await put('/nanos/4', '', [file('b')]);

        expect(readDraft('/nanos/4').problem).toBe(FILES_GONE);
    });

    test('gets it once, and no other chat does', () => {
        receive([share('Once')]);

        expect(choose('/nanos/1')).toBe(true);
        expect(choose('/nanos/2')).toBe(false);
        expect(takeFor('/nanos/2')).toBeUndefined();
        expect(takeFor('/nanos/1')?.text).toBe('Once');
        expect(takeFor('/nanos/1')).toBeUndefined();
    });

    test('keeps the files picked in it only while something shared waits', async () => {
        await put('/nanos/1', '', [file('mine.txt')]);
        receive([share('a')]);
        leave('/nanos/1');
        expect(names('/nanos/1')).toEqual(['mine.txt']);

        drop();
        leave('/nanos/1');
        expect(names('/nanos/1')).toEqual([]);
    });

    test('gets nothing that came after they looked', () => {
        receive([share('seen'), share('unseen')]);

        expect(chooseChat('/nanos/1', ['seen'])).toBe(true);
        expect(takeFor('/nanos/1')?.text).toBe('seen');
        expect(texts()).toEqual(['unseen']);
    });

    test('that did not open gives it back', () => {
        receive([share('a')]);
        choose('/nanos/1');
        expect(readSharing().isOpening).toBe(true);
        expect(readSharing().shares).toEqual([]);

        chooseAgain();
        expect(readSharing()).toMatchObject({ isOpening: false, shares: [{ text: 'a' }] });
    });
});

describe('what waits', () => {
    test('grows, in order, also when a photo takes long', async () => {
        const { photo, finish } = slowPhoto();
        receive([share('one', 'one', [photo])]);
        expect(readSharing().shares[0]?.files).toEqual([photo]);

        receive([share('two', 'two', [file('b.txt')])]);
        await finish();

        expect(texts()).toEqual(['one', 'two']);
        expect(
            readSharing().shares.flatMap(({ files }) => files.map((shared) => shared.name)),
        ).toEqual(['photo.png', 'b.txt']);
    });

    test('is there once, however often the worker gives it', () => {
        receive([share('one')]);
        receive([share('one'), share('two')]);

        expect(texts()).toEqual(['one', 'two']);
    });

    test('stays apart in the message too', () => {
        receive([share('one'), share('two')]);
        choose('/nanos/1');

        expect(takeFor('/nanos/1')?.text).toBe('one\n\ntwo');
    });

    test('can be removed one by one', () => {
        receive([share('one'), share('two'), { ...share('film', ''), isLeftOut: true }]);
        remove('one');
        expect(texts()).toEqual(['two', '']);
        expect(browser.told.at(-1)).toEqual({ done: ['one'] });

        // Nothing is left to choose a chat for...
        remove('two');
        expect(isSharing()).toBe(false);
        expect(browser.told.at(-1)).toEqual({ done: ['two', 'film'] });
    });

    test('keeps the page from loading again by itself', () => {
        const work = { path: '/nanos/1', dialog: false, panel: false, running: 0 };
        expect(mayReload(work)).toBe(true);
        receive([share('one')]);
        expect(mayReload(work)).toBe(false);
    });
});

describe('the next person', () => {
    test.each(['', '2'])('gets nothing (%p)', (next) => {
        receive([share('My payslip', 'My payslip', [file('payslip.txt')])]);
        sharesAreFor(next);

        expect(isSharing()).toBe(false);
        expect(browser.told.at(-1)).toEqual({ person: next });
    });

    test('gets nothing that was still being made smaller', async () => {
        const { photo, finish } = slowPhoto();
        receive([share('one', 'one', [photo])]);
        sharesAreFor('');
        sharesAreFor('2');
        await finish();

        expect(isSharing()).toBe(false);
    });

    test('nor finds it in a chat they both have', async () => {
        const { photo, finish } = slowPhoto();
        await put('/nanos/1', '', [photo]);
        forgetDrafts();
        await finish();

        expect(readDraft('/nanos/1')).toMatchObject({ picks: [], preparing: 0 });
    });

    test('nor what the worker answers the one before', async () => {
        browser.controller.answer = [share('one')];
        const looking = lookForShares();
        sharesAreFor('2');
        await looking;

        expect(isSharing()).toBe(false);
    });

    test('a guest takes nothing', async () => {
        expect(taker()).toMatchObject({ person: '1' });
        sharesAreFor('');
        browser.controller.answer = [share('one')];
        await lookForShares();

        expect(taker()).toBe(false);
        expect(isSharing()).toBe(false);
    });
});

describe('a load of the page', () => {
    test('finds what the worker still has, and says whose page it is', async () => {
        browser.controller.answer = [share('one', 'one', [file('a.txt')])];
        await lookForShares();

        expect(browser.told.at(-1)).toEqual({ person: '1' });
        expect(readSharing().shares[0]?.files).toHaveLength(1);
    });

    test('puts it in the chat that was chosen, or lets them choose again', async () => {
        browser.controller.answer = [
            { ...share('one'), chat: '/nanos/1' },
            { ...share('two'), chat: '/nanos/2' },
        ];
        await lookForShares();

        expect(takeFor('/nanos/1')?.text).toBe('one');
        expect(texts()).toEqual(['two']);
    });

    test('is over for a page someone comes back to, whatever it still had', async () => {
        receive([share('in a chat by now')]);
        const told = browser.told.length;
        browser.controller.answer = [share('still waits')];
        shareAgain();
        expect(isSharing()).toBe(false);
        await lookForShares();

        expect(texts()).toEqual(['still waits']);
        expect(browser.told.slice(told)).toEqual([{ person: '1' }]);
    });

    test('only asks by itself in a tab where something waited', async () => {
        browser.controller.answer = [share('one')];
        resumeSharing();
        await Bun.sleep(5);
        expect(isSharing()).toBe(false);

        browser.sessionStorage.setItem('sharing', 'yes');
        resumeSharing();
        await Bun.sleep(5);
        expect(isSharing()).toBe(true);
    });

    test('the worker keeps it until it is in a chat or dropped', () => {
        receive([share('one')]);
        choose('/nanos/1');
        handOver();
        expect(browser.told.at(-1)).toMatchObject({
            keep: [{ id: 'one', person: '1', chat: '/nanos/1' }],
        });
        expect(browser.told).not.toContainEqual({ done: ['one'] });

        takeFor('/nanos/1');
        expect(browser.told.at(-1)).toEqual({ done: ['one'] });

        receive([share('two')]);
        drop();
        expect(browser.told.at(-1)).toEqual({ done: ['two'] });
    });

    test('reaches a worker that is not in charge of the page', async () => {
        browser.serviceWorker.controller = null;
        sharesAreFor('2');
        await Bun.sleep(5);

        expect(browser.told.at(-1)).toEqual({ person: '2' });
    });
});
