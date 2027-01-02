import { expect, test } from 'bun:test';

import { withPagePin } from '@/lib/page-pins';

const page = (id: number, pinned: boolean) => ({ id, pinned }) as never;

test('a pin shows everywhere on the page before the server answered', () => {
    const props = {
        artifact: { page: page(1, false), shown: 'the version' } as never,
        pages: [page(1, false), page(2, true)],
        pinnedPages: [{ id: 2 }] as never,
    };

    expect(withPagePin(props, 1, true)).toEqual({
        artifact: { page: page(1, true), shown: 'the version' } as never,
        pages: [page(1, true), page(2, true)],
    });
    expect(withPagePin(props, 2, false)).toMatchObject({
        pages: [page(1, false), page(2, false)],
        pinnedPages: [],
    });
    expect(withPagePin({ artifact: null }, 1, true)).toEqual({});
});
