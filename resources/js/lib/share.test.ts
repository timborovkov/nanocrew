import { afterEach, expect, test } from 'bun:test';

import { FILES_GONE, readDraft, changeDraft, forgetDrafts } from '@/lib/drafts';
import { claim, fill, forgetShared, readShared, receive, takeShared } from '@/lib/share';

afterEach(forgetDrafts);

const file = (name: string, bytes = 1) => new File([new Uint8Array(bytes)], name);
const names = (chat: string) => readDraft(chat).picks.map((picked) => picked.file.name);

test('what was shared goes after what was typed, and waits there', () => {
    fill('/nanos/1', { text: 'Look at this', files: [] });
    fill('/nanos/1', { text: 'https://example.com', files: [file('a.txt')] });

    const { text, sending } = readDraft('/nanos/1');

    expect(text).toBe('Look at this\nhttps://example.com');
    expect(names('/nanos/1')).toEqual(['a.txt']);
    expect(sending).toBeUndefined();
});

test('the limits for files hold here too', () => {
    fill('/nanos/2', {
        text: '',
        files: [file('big', 10 * 1024 * 1024 + 1), ...'abcde'.split('').map((name) => file(name))],
    });

    expect(names('/nanos/2')).toEqual(['a', 'b', 'c', 'd']);
    expect(readDraft('/nanos/2').problem).toBeDefined();
});

test('files that are in the message already count', () => {
    fill('/nanos/3', { text: '', files: ['a', 'b', 'c'].map((name) => file(name)) });
    fill('/nanos/3', { text: '', files: ['d', 'e'].map((name) => file(name)) });

    expect(names('/nanos/3')).toEqual(['a', 'b', 'c', 'd']);
    expect(readDraft('/nanos/3').problem).toBeDefined();
});

test('it still says that other files are gone', () => {
    changeDraft('/nanos/4', () => ({ problem: FILES_GONE }));
    fill('/nanos/4', { text: '', files: [file('b')] });

    expect(readDraft('/nanos/4').problem).toBe(FILES_GONE);
});

test('only one chat gets it, however often someone taps', async () => {
    await receive({ text: 'Once', files: [] });

    expect(claim()?.text).toBe('Once');
    expect(claim()).toBeUndefined();
});

test('nothing is left for whoever comes next', async () => {
    await receive({ text: 'My payslip', files: [file('payslip.txt')] });
    forgetShared();

    expect(readShared()).toBeUndefined();
});

test('a worker that says nothing does not keep anyone waiting', async () => {
    expect(await takeShared({ postMessage: () => undefined }, 1)).toBeUndefined();
    expect(await takeShared(null)).toBeUndefined();
});
