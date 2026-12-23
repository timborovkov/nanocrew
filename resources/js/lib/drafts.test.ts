import { afterEach, beforeEach, describe, expect, test } from 'bun:test';

import {
    changeDraft,
    finishSending,
    forgetDrafts,
    leaveDraft,
    readDraft,
    returnSending,
    startSending,
} from '@/lib/drafts';
import { pick } from '@/lib/files';

const file = (name: string) => pick(new File(['x'], name));
const names = (nanoId: number) => readDraft(nanoId).picks.map((picked) => picked.file.name);

test('each nano has its own draft', () => {
    changeDraft(1, () => ({ text: 'One' }));
    changeDraft(2, () => ({ text: 'Two' }));

    expect(readDraft(1).text).toBe('One');
    expect(readDraft(2).text).toBe('Two');
});

test('what is added while sending stays', () => {
    changeDraft(3, () => ({ text: 'Sent', picks: [file('sent.txt')] }));
    expect(startSending(3).text).toBe('Sent');
    changeDraft(3, ({ picks }) => ({ text: 'Next', picks: [...picks, file('next.txt')] }));
    finishSending(3);

    expect(readDraft(3).text).toBe('Next');
    expect(names(3)).toEqual(['next.txt']);
    expect(readDraft(3).sending).toBeUndefined();
});

test('a message that did not arrive comes back first', () => {
    changeDraft(4, () => ({ text: 'Sent', picks: [file('sent.txt')] }));
    startSending(4);
    changeDraft(4, ({ picks }) => ({ text: 'Next', picks: [...picks, file('next.txt')] }));
    returnSending(4, 'No connection.');

    expect(readDraft(4).text).toBe('Sent\nNext');
    expect(names(4)).toEqual(['sent.txt', 'next.txt']);
    expect(readDraft(4).problem).toBe('No connection.');
});

test('leaving keeps the text, and a message on its way', () => {
    changeDraft(5, () => ({ text: 'Sent', picks: [file('sent.txt')] }));
    startSending(5);
    changeDraft(5, () => ({ text: 'Next', picks: [file('next.txt')] }));
    leaveDraft(5);

    expect(readDraft(5).text).toBe('Next');
    expect(names(5)).toEqual([]);

    returnSending(5, 'No connection.');
    expect(names(5)).toEqual(['sent.txt']);
});

describe('a reload of the page', () => {
    const kept = new Map<string, string>();
    const answers = { key: '4-0', by: 'assistant', text: 'The plan' } as const;
    // What the next page would find...
    const reloaded = (nanoId: number) => {
        const [text = '{}'] = [kept.get(`draft-${nanoId}`)];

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

    test('brings back the words and what they answer', () => {
        kept.set('draft-6', JSON.stringify({ text: 'Yes', answers }));

        expect(readDraft(6)).toMatchObject({ text: 'Yes', answers, picks: [] });
        changeDraft(6, () => ({ answers: undefined }));
        expect(reloaded(6)).toEqual({ text: 'Yes' });
    });

    test('keeps a message until the server has it', () => {
        changeDraft(7, () => ({ text: 'Sent', answers }));
        expect(startSending(7).answers).toEqual(answers);
        expect(readDraft(7).answers).toBeUndefined();
        expect(reloaded(7)).toEqual({ text: 'Sent', answers });

        returnSending(7, 'No connection.');
        expect(readDraft(7)).toMatchObject({ text: 'Sent', answers });

        startSending(7);
        finishSending(7);
        expect(kept.has('draft-7')).toBe(false);
    });

    test('leaves nothing after logging out', () => {
        changeDraft(9, () => ({ text: 'Private' }));
        // From before the page was loaded again, in a chat nobody has opened since...
        kept.set('draft-10', JSON.stringify({ text: 'Private too' }));
        kept.set('theme', 'dark');
        forgetDrafts();

        expect([...kept.keys()]).toEqual(['theme']);
        expect(readDraft(9).text).toBe('');
    });

    test('shrugs off something it can’t read', () => {
        kept.set('draft-8', '{');

        expect(readDraft(8).text).toBe('');
    });
});
