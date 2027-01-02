import { describe, expect, test } from 'bun:test';

import { changedLinesOf, siteOf, stageOf } from '@/lib/pulls';
import type { PullRequest } from '@/lib/types';

const pull = (change: Partial<PullRequest> = {}): PullRequest => ({
    id: 1,
    nano_id: 1,
    run_id: 1,
    call_id: null,
    address: 'https://github.com/mara/shop/pull/12',
    repository: 'mara/shop',
    number: 12,
    title: 'Keep the cart',
    state: 'open',
    checks: null,
    review: null,
    conflicts: false,
    additions: 3,
    deletions: 1,
    files: 1,
    head: 'a1',
    branch: 'claude/1',
    into_branch: 'main',
    on_github: true,
    ...change,
});

describe('stageOf', () => {
    test('says what matters most', () => {
        const names = [
            pull({ state: null }),
            pull(),
            pull({ state: 'draft' }),
            pull({ checks: 'running', review: 'approved' }),
            pull({ checks: 'failed', review: 'approved', conflicts: true }),
            pull({ conflicts: true, review: 'approved' }),
            pull({ review: 'changes_requested', checks: 'running' }),
            pull({ review: 'approved', checks: 'passed' }),
            pull({ state: 'merged', checks: 'failed' }),
            pull({ state: 'closed' }),
        ].map((one) => stageOf(one)?.name);

        expect(names).toEqual([
            undefined,
            'Open',
            'Draft',
            'Actions running',
            'Actions failed',
            'Has conflicts',
            'Changes requested',
            'Approved',
            'Merged',
            'Closed',
        ]);
    });

    test('still says that it’s a draft', () => {
        expect(stageOf(pull({ state: 'draft', checks: 'failed' }))?.note).toBe('Still a draft');
        expect(stageOf(pull({ state: 'draft', checks: 'passed' }))?.note).toBe('Actions passed');
    });
});

test('siteOf names the sites people know', () => {
    expect(siteOf('https://github.com/a/b/pull/1')).toBe('GitHub');
    expect(siteOf('http://git.home.arpa:3000/a/b/pulls/1')).toBe('git.home.arpa:3000');
});

describe('changedLinesOf', () => {
    test('numbers each line as the file has it', () => {
        const patch = [
            '@@ -16,4 +16,5 @@ class Cart',
            ' one',
            '-two',
            '+2',
            '+--- 3',
            ' four',
            '@@ -40 +41 @@',
            '-end',
            '\\ No newline at end of file',
            '+end',
        ].join('\n');

        expect(
            changedLinesOf(patch).map(({ kind, number, text }) => `${kind} ${number} ${text}`),
        ).toEqual([
            'gap undefined class Cart',
            'same 16 one',
            'removed 17 two',
            'added 17 2',
            'added 18 --- 3',
            'same 19 four',
            'gap undefined ',
            'removed 40 end',
            'added 41 end',
        ]);
    });

    test('takes Windows line endings off', () => {
        const lines = changedLinesOf('@@ -1,2 +1,2 @@\r\n-old\r\n+a\rb\r\n same\r');

        expect(lines.map(({ text }) => text)).toEqual(['old', 'a\rb', 'same']);
    });

    test('has no gap before a new file', () => {
        expect(changedLinesOf('@@ -0,0 +1,2 @@\n+a\n+\n')).toEqual([
            { at: 0, kind: 'added', number: 1, text: 'a' },
            { at: 1, kind: 'added', number: 2, text: '' },
        ]);
    });
});
