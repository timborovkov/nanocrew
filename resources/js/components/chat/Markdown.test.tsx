import { afterAll, expect, mock, test } from 'bun:test';

import Markdown from '@/components/chat/Markdown';
import * as markdown from '@/lib/markdown';

const real = { ...markdown };

afterAll(async () => {
    await mock.module('@/lib/markdown', () => real);
});

test('text that breaks while it is being written stays inside the attempt to draw it', async () => {
    await mock.module('@/lib/markdown', () => ({
        ...real,
        settleStreaming: () => {
            throw new SyntaxError('Too large');
        },
    }));

    // An error out here, above the boundary, would leave the page blank...
    expect(() => Markdown.type({ text: 'Hi', streaming: true })).not.toThrow();
});
