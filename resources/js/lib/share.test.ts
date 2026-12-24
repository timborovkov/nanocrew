import { expect, test } from 'bun:test';

import { readDraft } from '@/lib/drafts';
import { fill } from '@/lib/share';

const file = (name: string, bytes = 1) => new File([new Uint8Array(bytes)], name);

test('what was shared goes after what was typed, and waits there', async () => {
    await fill('/nanos/1', { text: 'Look at this', files: [] });
    await fill('/nanos/1', { text: 'https://example.com', files: [file('a.txt')] });

    const { text, picks, sending } = readDraft('/nanos/1');

    expect(text).toBe('Look at this\nhttps://example.com');
    expect(picks.map((picked) => picked.file.name)).toEqual(['a.txt']);
    expect(sending).toBeUndefined();
});

test('the limits for files hold here too', async () => {
    await fill('/nanos/2', {
        text: '',
        files: [file('big', 10 * 1024 * 1024 + 1), ...'abcde'.split('').map((name) => file(name))],
    });

    const { picks, problem } = readDraft('/nanos/2');

    expect(picks).toHaveLength(4);
    expect(problem).toBeDefined();
});
