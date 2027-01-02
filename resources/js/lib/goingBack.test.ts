import { expect, onTestFinished, test } from 'bun:test';

import { ALOUD, NO_LIVE } from '@/lib/aloud.fake';
import { fakeBrowser } from '@/lib/browser.fake';
import { startDictation } from '@/lib/dictation';
import { learnPlace } from '@/lib/transcribe';
import { guardGoingBack, isForSomeoneElse, isMixed, isNewHere } from '@/lib/goingBack';
import { fakeMicrophone } from '@/lib/microphone.fake';
import { isSharing, receive, sharesAreFor } from '@/lib/share';
import type { Voice } from '@/lib/types';

const SPEAKS: Voice = {
    listens: 'model',
    has_server: false,
    listener: {
        id: 'openai',
        provider: 'open_ai',
        label: 'OpenAI',
        is_elsewhere: false,
        model: 'gpt-transcribe',
        name: 'GPT Transcribe',
        connection_id: 1,
        picked: false,
    },
    gone: null,
    told: true,
    sends_at_once: false,
    aloud: ALOUD,
    live: NO_LIVE,
};

const entry = (userId?: number | null) => ({
    page: { props: userId === undefined ? {} : { userId } },
});
const encrypted = { page: new ArrayBuffer(8) };

test('an entry only counts for whoever it was made for', () => {
    expect(isForSomeoneElse(entry(1), '1', '1')).toBe(false);
    expect(isForSomeoneElse(entry(1), '2', '2')).toBe(true);
    // They logged out, or it isn't known who is here...
    expect(isForSomeoneElse(entry(1), '1', '')).toBe(true);
    expect(isForSomeoneElse(entry(1), null, null)).toBe(true);
    // The login page, for someone who is in by now...
    expect(isForSomeoneElse(entry(null), '1', '1')).toBe(true);
    expect(isForSomeoneElse(entry(null), null, '')).toBe(false);
});

test('an encrypted entry goes by whose pages this tab had', () => {
    expect(isForSomeoneElse(encrypted, '1', '1')).toBe(false);
    // Someone logged out or in, in another tab...
    expect(isForSomeoneElse(encrypted, '1', '')).toBe(true);
    expect(isForSomeoneElse(encrypted, '1', '2')).toBe(true);
    expect(isForSomeoneElse(encrypted, null, '')).toBe(false);
    // Nothing may be kept...
    expect(isForSomeoneElse(encrypted, null, null)).toBe(false);
});

test('what belongs to nobody stays', () => {
    expect(isForSomeoneElse(entry(), '1', '2')).toBe(false);
    expect(isForSomeoneElse(null, '1', '2')).toBe(false);
    expect(isForSomeoneElse({}, '1', '2')).toBe(false);
});

test('an answer for someone else never joins the page on screen', () => {
    expect(isMixed('1', '2')).toBe(true);
    expect(isMixed('1', '1')).toBe(false);
    // Logging in and out brings a whole page...
    expect(isMixed('', '2')).toBe(false);
    expect(isMixed('1', '')).toBe(false);
    expect(isMixed(undefined, '2')).toBe(false);
});

test('a tab stays theirs while they are logged out', () => {
    expect(isNewHere('2', '1')).toBe(true);
    expect(isNewHere('1', '1')).toBe(false);
    expect(isNewHere('', '1')).toBe(false);
    expect(isNewHere('1', null)).toBe(false);
});

test('what was shared is gone before a page of anyone else is shown', () => {
    const browser = fakeBrowser();
    const page = (userId: number | null) => ({ props: { userId } });
    const share = () => receive([{ id: crypto.randomUUID(), text: 'My payslip', files: [] }]);

    try {
        // Another tab says it was someone else, or they came in some other way...
        sharesAreFor('1');
        share();
        browser.parts.set('script[data-page="app"]', { textContent: JSON.stringify(page(2)) });
        expect(guardGoingBack()).toBe(true);
        expect(isSharing()).toBe(false);
        expect(browser.told.at(-1)).toEqual({ person: '2' });

        share();
        browser.say('beforeUpdate', { page: page(2) });
        expect(isSharing()).toBe(true);
        const shown = (persisted: boolean) =>
            browser.window.dispatchEvent(Object.assign(new Event('pageshow'), { persisted }));
        shown(false);
        expect(isSharing()).toBe(true);
        // It's from before, and may be in a chat by now...
        shown(true);
        expect(isSharing()).toBe(false);
        share();
        browser.say('beforeUpdate', { page: page(null) });
        expect(isSharing()).toBe(false);
        expect(browser.told.at(-1)).toEqual({ person: '' });

        browser.say('navigate', { page: page(null) });
        browser.say('beforeUpdate', { page: page(3) });
        expect(browser.told.at(-1)).toEqual({ person: '3' });
    } finally {
        sharesAreFor('');
        browser.close();
    }
});

// It's the last one, because nothing counts any more on a page that's on its way out.
test('nobody goes on listening behind a page that is on its way out', async () => {
    const browser = fakeMicrophone();
    const order: string[] = [];
    const onPage = {
        addEventListener: () => undefined,
        createElement: () => ({}),
        querySelector: () => null,
        body: { style: {} },
        documentElement: { append: () => undefined },
    };
    const document = Object.getOwnPropertyDescriptor(globalThis, 'document');
    Object.defineProperty(globalThis, 'document', { value: onPage, configurable: true });
    Object.assign(window, {
        history: { state: null, replaceState: () => undefined },
        location: { reload: () => order.push(browser.holdsTab() ? 'held up' : 'loaded') },
    });

    onTestFinished(() => {
        browser.remove();

        if (document) {
            Object.defineProperty(globalThis, 'document', document);
        } else {
            Reflect.deleteProperty(globalThis, 'document');
        }
    });

    guardGoingBack();
    learnPlace(1, SPEAKS);
    startDictation({ chat: '/nanos/1', name: 'Pip', person: 1 }, SPEAKS, {
        isSecure: true,
        records: true,
        recognises: true,
        isIPhone: false,
    });
    await Bun.sleep(1);
    expect(browser.isListening()).toBe(true);

    window.dispatchEvent(Object.assign(new Event('popstate'), { state: entry(2) }));
    await Bun.sleep(1);
    expect(order).toEqual(['loaded']);
    expect(browser.isListening()).toBe(false);
});
