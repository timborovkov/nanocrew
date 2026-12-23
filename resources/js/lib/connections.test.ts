import { expect, test } from 'bun:test';

import { firstChoice } from '@/lib/connections';

test('firstChoice picks the nanos a new connection starts with', () => {
    const crew = [{ id: 1 }, { id: 2 }, { id: 3 }];
    const all = { all_nanos: true, nano_ids: [] };

    expect(firstChoice(crew, '/settings/connections', undefined)).toEqual(all);
    expect(firstChoice(crew, '/settings/connections?nano=2', undefined)).toEqual({
        all_nanos: false,
        nano_ids: [2],
    });
    expect(firstChoice(crew, '/settings/connections?nano=9', undefined)).toEqual(all);

    // A sign-in that failed gives back what was picked, without nanos that left...
    expect(firstChoice(crew, '/settings/connections', [3, 9])).toEqual({
        all_nanos: false,
        nano_ids: [3],
    });
    expect(firstChoice(crew, '/settings/connections', [])).toEqual({
        all_nanos: false,
        nano_ids: [],
    });
});
