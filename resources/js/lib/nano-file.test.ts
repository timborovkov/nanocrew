import { expect, test } from 'bun:test';

import { pickedIn } from '@/lib/nano-file';
import type { Draft } from '@/lib/nano-file';

const draft: Draft = {
    id: 'nano',
    name: 'Pip',
    role: '',
    introduction: '',
    job: '',
    look: null,
    memories: [],
    skills: [],
    routines: [],
    to_do: [],
    left_out: [],
    secrets: [],
    had_hidden: false,
    by_others: false,
    seen: 'one',
};

test('what was ticked only counts for the draft it was in', () => {
    const picked = { seen: 'one', ids: new Set(['m0']) };

    expect([...pickedIn(draft, undefined)]).toEqual([]);
    expect([...pickedIn(draft, picked)]).toEqual(['m0']);
    expect([...pickedIn({ ...draft, seen: 'two' }, picked)]).toEqual([]);
});
