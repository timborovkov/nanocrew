import { expect, test } from 'bun:test';

import { dropRoutineDraft, keepRoutineDraft, readRoutineDraft } from '@/lib/routine-drafts';
import { NEW_WHEN } from '@/lib/schedules';

const before = {
    name: 'News',
    instruction: 'Read it.',
    when: [NEW_WHEN],
    only_when: [],
    to_telegram: false,
};
const draft = { open: 7, before, form: { ...before, name: 'Morning news' } };

test('each nano keeps its own draft until it is dropped', () => {
    keepRoutineDraft(1, draft);

    expect(readRoutineDraft(1)).toEqual(draft);
    expect(readRoutineDraft(2)).toBeUndefined();

    dropRoutineDraft(1);
    expect(readRoutineDraft(1)).toBeUndefined();
});

test('nothing is kept once it says what it said before', () => {
    keepRoutineDraft(3, draft);
    keepRoutineDraft(3, { ...draft, form: { ...before } });

    expect(readRoutineDraft(3)).toBeUndefined();
});
