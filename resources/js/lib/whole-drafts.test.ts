import { expect, test } from 'bun:test';

import { createDrafts } from '@/lib/whole-drafts';

const where = { nano_id: 1, group_id: null, side_chat_id: null, subagent_id: null };
const call = (id: string, output: string | null = null) => ({ id, output });
const whole = (version: number, text: string, tools: object[] = []) =>
    JSON.stringify({ type: 'draft', ...where, draft: { version, run_id: 7, text, tools } });
const added = (after: number, version: number, text: string, tools: unknown[] = []) =>
    JSON.stringify({ type: 'draft_added', ...where, after, version, text, tools });
const read = (drafts: ReturnType<typeof createDrafts>, data: string) =>
    JSON.parse(drafts.read(data) ?? 'null') as unknown;

test('what’s added to a draft comes out as the whole one', () => {
    const drafts = createDrafts();

    expect(drafts.read(whole(3, 'One and '))).toBe(whole(3, 'One and '));
    expect(read(drafts, added(3, 5, 'two', [[0, call('a')]]))).toEqual(
        JSON.parse(whole(5, 'One and two', [call('a')])),
    );
    expect(
        read(
            drafts,
            added(5, 6, '', [
                [0, call('a', 'done')],
                [1, call('b')],
            ]),
        ),
    ).toEqual(JSON.parse(whole(6, 'One and two', [call('a', 'done'), call('b')])));

    // A new step starts over...
    expect(read(drafts, whole(7, 'Next'))).toEqual(JSON.parse(whole(7, 'Next')));
});

test('what adds to a draft that never came is left out, and all else goes on as it is', () => {
    const drafts = createDrafts();
    const changed = '{"type":"changed","nano_id":1}';
    const connected = '{"type":"connected"}';

    expect(drafts.read(changed)).toBe(changed);
    expect(drafts.read(added(1, 2, 'two'))).toBeUndefined();

    drafts.read(whole(1, 'One and '));
    expect(drafts.read(added(2, 3, 'two'))).toBeUndefined();

    // The server starts over with each connection...
    expect(drafts.read(connected)).toBe(connected);
    expect(drafts.read(added(1, 2, 'two'))).toBeUndefined();
});
