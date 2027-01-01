import { afterEach, beforeEach, describe, expect, test } from 'bun:test';

import {
    changeDraft,
    changeQuietly,
    finishSending,
    forgetDrafts,
    FILES_GONE,
    holdsFiles,
    land,
    leaveDraft,
    readDraft,
    returnSending,
    startSending,
    subscribe,
    tellTyped,
} from '@/lib/drafts';
import { pick } from '@/lib/files';

const file = (name: string) => pick(new File(['x'], name));
const names = (chat: string) => readDraft(chat).picks.map((picked) => picked.file.name);

test('files are held while they are picked, get ready or are sent', () => {
    forgetDrafts();
    expect(holdsFiles()).toBe(false);

    changeDraft('/nanos/20', () => ({ preparing: 1 }));
    expect(holdsFiles()).toBe(true);

    changeDraft('/nanos/20', () => ({ preparing: 0, picks: [file('a.txt')] }));
    expect(holdsFiles()).toBe(true);

    startSending('/nanos/20');
    expect(holdsFiles()).toBe(true);

    finishSending('/nanos/20');
    expect(holdsFiles()).toBe(false);
});

test('each nano has its own draft', () => {
    changeDraft('/nanos/1', () => ({ text: 'One' }));
    changeDraft('/nanos/2', () => ({ text: 'Two' }));

    expect(readDraft('/nanos/1').text).toBe('One');
    expect(readDraft('/nanos/2').text).toBe('Two');
});

test('what is added while sending stays', () => {
    changeDraft('/nanos/3', () => ({ text: 'Sent', picks: [file('sent.txt')] }));
    expect(startSending('/nanos/3').text).toBe('Sent');
    changeDraft('/nanos/3', ({ picks }) => ({ text: 'Next', picks: [...picks, file('next.txt')] }));
    finishSending('/nanos/3');

    expect(readDraft('/nanos/3').text).toBe('Next');
    expect(names('/nanos/3')).toEqual(['next.txt']);
    expect(readDraft('/nanos/3').sending).toBeUndefined();
});

test('a message that did not arrive comes back first', () => {
    changeDraft('/nanos/4', () => ({ text: 'Sent', picks: [file('sent.txt')] }));
    startSending('/nanos/4');
    changeDraft('/nanos/4', ({ picks }) => ({ text: 'Next', picks: [...picks, file('next.txt')] }));
    returnSending('/nanos/4', 'No connection.');

    expect(readDraft('/nanos/4').text).toBe('Sent\nNext');
    expect(names('/nanos/4')).toEqual(['sent.txt', 'next.txt']);
    expect(readDraft('/nanos/4').problem).toBe('No connection.');
});

test('leaving keeps the text, and a message on its way', () => {
    changeDraft('/nanos/5', () => ({ text: 'Sent', picks: [file('sent.txt')] }));
    startSending('/nanos/5');
    changeDraft('/nanos/5', () => ({ text: 'Next', picks: [file('next.txt')] }));
    leaveDraft('/nanos/5');

    expect(readDraft('/nanos/5').text).toBe('Next');
    expect(names('/nanos/5')).toEqual([]);

    returnSending('/nanos/5', 'No connection.');
    expect(names('/nanos/5')).toEqual(['sent.txt']);
});

test('a sent message shows until the chat has it', () => {
    changeDraft('/nanos/20', () => ({ text: 'Sent' }));
    const sent = startSending('/nanos/20', { after: 'before' });

    expect(readDraft('/nanos/20').outgoing).toMatchObject({ text: 'Sent', after: 'before' });

    finishSending('/nanos/20');
    expect(readDraft('/nanos/20').outgoing).toBeDefined();

    changeDraft('/nanos/20', () => ({ text: 'Another' }));
    const next = startSending('/nanos/20', { after: 'sent' });
    // The first one coming to rest doesn't take the second one away...
    land('/nanos/20', sent);
    expect(readDraft('/nanos/20').outgoing?.text).toBe('Another');

    land('/nanos/20', next);
    expect(readDraft('/nanos/20').outgoing).toBeUndefined();
});

test('only for people stays on for the next message, and comes back with one that did not arrive', () => {
    forgetDrafts();
    changeDraft('/groups/9', () => ({ text: 'Lunch?', forPeople: true }));

    expect(startSending('/groups/9', {}).forPeople).toBe(true);
    expect(readDraft('/groups/9')).toMatchObject({ text: '', forPeople: true });
    expect(readDraft('/groups/9').outgoing?.forPeople).toBe(true);

    // Turned off since, but these words were never for a nano...
    changeDraft('/groups/9', () => ({ forPeople: undefined }));
    returnSending('/groups/9', 'Lost');
    expect(readDraft('/groups/9')).toMatchObject({ text: 'Lunch?', forPeople: true });
});

test('a queued message does not show in the chat', () => {
    changeDraft('/nanos/22', () => ({ text: 'Later' }));
    startSending('/nanos/22');

    expect(readDraft('/nanos/22').sending?.text).toBe('Later');
    expect(readDraft('/nanos/22').outgoing).toBeUndefined();
});

test('a message that did not arrive no longer shows in the chat', () => {
    changeDraft('/nanos/21', () => ({ text: 'Sent' }));
    startSending('/nanos/21', {});
    returnSending('/nanos/21', 'No connection.');

    expect(readDraft('/nanos/21').outgoing).toBeUndefined();
});

test('picked mentions go with their message', () => {
    changeDraft('/groups/1', () => ({
        text: '@Scout',
        mentions: [{ id: 7, name: 'Scout', at: 0 }],
    }));
    expect(startSending('/groups/1').mentions).toMatchObject([{ id: 7 }]);
    expect(readDraft('/groups/1').mentions).toEqual([]);
    changeDraft('/groups/1', () => ({
        text: 'Hi @Rex',
        mentions: [{ id: 8, name: 'Rex', at: 3 }],
    }));

    returnSending('/groups/1', 'No connection.');
    // The first message goes in front, so what was picked since moves along...
    expect(readDraft('/groups/1')).toMatchObject({
        text: '@Scout\nHi @Rex',
        mentions: [
            { id: 7, at: 0 },
            { id: 8, at: 10 },
        ],
    });
});

describe('a reload of the page', () => {
    const kept = new Map<string, string>();
    const answers = { key: '4-0', by: 'assistant', text: 'The plan' } as const;
    // What the next page would find...
    const reloaded = (chat: string) => {
        const [text = '{}'] = [kept.get(`draft-${chat}`)];

        return JSON.parse(text) as unknown;
    };

    beforeEach(() => {
        const methods = {
            getItem: (name: string) => kept.get(name) ?? null,
            setItem: (name: string, value: string) => kept.set(name, value),
            removeItem: (name: string) => kept.delete(name),
        };

        // Like a browser's, it has what's kept as its own keys...
        Object.assign(globalThis, {
            sessionStorage: new Proxy(methods, {
                ownKeys: () => [...kept.keys()],
                getOwnPropertyDescriptor: () => ({ enumerable: true, configurable: true }),
            }),
        });
    });

    afterEach(() => {
        kept.clear();
        Reflect.deleteProperty(globalThis, 'sessionStorage');
    });

    test('keeps that messages are only for people, also without words', () => {
        changeDraft('/groups/10', () => ({ forPeople: true }));
        expect(reloaded('/groups/10')).toMatchObject({ forPeople: true });

        kept.set('draft-/groups/11', JSON.stringify({ text: '', forPeople: true }));
        expect(readDraft('/groups/11').forPeople).toBe(true);
    });

    test('brings back the words and what they answer', () => {
        kept.set('draft-/nanos/6', JSON.stringify({ text: 'Yes', answers }));

        expect(readDraft('/nanos/6')).toMatchObject({
            text: 'Yes',
            replies: [answers],
            picks: [],
        });
        changeDraft('/nanos/6', () => ({ replies: [] }));
        expect(reloaded('/nanos/6')).toEqual({ text: 'Yes', mentions: [], replies: [] });
    });

    test('says that picked files are gone, unless they were let go before', () => {
        changeDraft('/nanos/10', () => ({ picks: [file('a.txt')] }));
        kept.set('draft-/nanos/11', kept.get('draft-/nanos/10') ?? '');

        expect(readDraft('/nanos/11')).toMatchObject({ picks: [], problem: FILES_GONE });
        leaveDraft('/nanos/10');
        expect(reloaded('/nanos/10')).toEqual({});
    });

    test('keeps a message until the server has it', () => {
        changeDraft('/nanos/7', () => ({ text: 'Sent', replies: [answers] }));
        expect(startSending('/nanos/7').replies).toEqual([answers]);
        expect(readDraft('/nanos/7').replies).toEqual([]);
        expect(reloaded('/nanos/7')).toEqual({ text: 'Sent', mentions: [], replies: [answers] });

        returnSending('/nanos/7', 'No connection.');
        expect(readDraft('/nanos/7')).toMatchObject({ text: 'Sent', replies: [answers] });

        startSending('/nanos/7');
        finishSending('/nanos/7');
        expect(kept.has('draft-/nanos/7')).toBe(false);
    });

    test('still knows who was picked after a reload', () => {
        const mentions = [{ id: 7, name: 'Scout', at: 0 }];

        changeDraft('/groups/2', () => ({ text: '@Scout go', mentions }));
        const saved = kept.get('draft-/groups/2') ?? '';
        kept.set('draft-/groups/3', saved);

        expect(readDraft('/groups/3')).toMatchObject({ text: '@Scout go', mentions });
    });

    test('leaves nothing after logging out', () => {
        changeDraft('/nanos/9', () => ({ text: 'Private' }));
        // From before the page was loaded again, in a chat nobody has opened since...
        kept.set('draft-/nanos/10', JSON.stringify({ text: 'Private too' }));
        kept.set('theme', 'dark');
        forgetDrafts();

        expect([...kept.keys()]).toEqual(['theme']);
        expect(readDraft('/nanos/9').text).toBe('');
    });

    test('shrugs off something it can’t read', () => {
        kept.set('draft-/nanos/8', '{');

        expect(readDraft('/nanos/8').text).toBe('');
    });
});

test('a typed letter is in the draft at once, and the page hears of it when they pause', async () => {
    let heard = 0;
    const stop = subscribe(() => {
        heard += 1;
    });

    changeDraft('/nanos/30', () => ({ text: 'On' }));
    changeQuietly('/nanos/30', () => ({ text: 'One' }));
    changeQuietly('/nanos/30', () => ({ text: 'One t' }));

    expect(readDraft('/nanos/30').text).toBe('One t');
    expect(heard).toBe(1);

    await Bun.sleep(400);
    expect(heard).toBe(2);

    // The page goes away before they pause...
    changeQuietly('/nanos/30', () => ({ text: 'Hello' }));
    tellTyped();
    expect(heard).toBe(3);

    stop();
});
