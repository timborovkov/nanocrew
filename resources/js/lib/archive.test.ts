import { expect, test } from 'bun:test';

import { withArchived, withRestored } from '@/lib/archive';
import type { Archived, Member, Nano } from '@/lib/types';

const ada = { id: 1, name: 'Ada' } as Member;
const bo = { id: 2, name: 'Bo' } as Archived;

test('an archived nano moves to the others at once, also on its own page', () => {
    const props = { crew: [ada], archived: [bo], nano: { id: 1, archived_at: null } as Nano };

    const shown = withArchived(props, ada, 'now');

    expect(shown).toMatchObject({ crew: [], nano: { id: 1, archived_at: 'now' } });
    expect(shown.archived.map(({ id }) => id)).toEqual([2, 1]);
    expect(withArchived({ ...props, nano: undefined }, ada, 'now')).not.toHaveProperty('nano');
});

test('a restored one can be written to at once', () => {
    const props = { crew: [], archived: [bo], nano: { id: 2, archived_at: 'then' } as Nano };

    expect(withRestored(props, bo)).toMatchObject({ nano: { id: 2, archived_at: null } });
    expect(withRestored(props, ada)).toBeUndefined();
});
