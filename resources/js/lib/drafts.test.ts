import { expect, test } from 'bun:test';

import {
    changeDraft,
    finishSending,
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
