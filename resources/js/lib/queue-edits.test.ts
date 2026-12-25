import { expect, test } from 'bun:test';

import { forgetDrafts } from '@/lib/drafts';
import { endEdit, readEdits, startEdit, writeEdit } from '@/lib/queue-edits';

const queued = (id: number) => ({ id, text: `Message ${id}`, files: [], reply_to: null });
const texts = (chat: string) => readEdits(chat).map(({ text }) => text);

test('what is being changed stays while something else is', () => {
    startEdit('/nanos/1', queued(5));
    writeEdit('/nanos/1', 5, 'Better');
    startEdit('/nanos/1', queued(6));
    startEdit('/nanos/2', queued(7));
    // Choosing it again doesn't start over...
    startEdit('/nanos/1', queued(5));

    expect(texts('/nanos/1')).toEqual(['Better', 'Message 6']);
    expect(texts('/nanos/2')).toEqual(['Message 7']);

    endEdit('/nanos/1', 5);
    expect(texts('/nanos/1')).toEqual(['Message 6']);

    // Whoever logs in next doesn't get them...
    forgetDrafts();
    expect(texts('/nanos/1')).toEqual([]);
});
