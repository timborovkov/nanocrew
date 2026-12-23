import { expect, test } from 'bun:test';

import type { Line } from '@/lib/activity';
import type { Said } from '@/lib/types';
import { firstOfWriter } from '@/lib/writers';

const said = (key: string, change: Partial<Said>): Line => ({
    kind: 'said',
    key,
    entry: {
        kind: 'said',
        key,
        by: 'user',
        text: key,
        trigger: 'message',
        files: [],
        reply_to: null,
        ...change,
    },
});

const ben = { writer: 'Ben' };

test('names whoever writes once, until someone or something comes between', () => {
    const lines = [
        said('own', {}),
        said('ben', ben),
        said('ben again', ben),
        said('own again', {}),
        said('reply', { by: 'assistant' }),
        said('after a reply', ben),
        said('restarted', { trigger: 'recovery' }),
        said('after a note', ben),
        said('next day', ben),
    ];
    const queued = [
        { key: 'queued', writer: 'Ben' },
        { key: 'cat', writer: 'Cat' },
    ];

    expect([...firstOfWriter(lines, queued, new Map([['next day', 'Today']]))]).toEqual([
        'own',
        'ben',
        'own again',
        'after a reply',
        'after a note',
        'next day',
        'cat',
    ]);
});
