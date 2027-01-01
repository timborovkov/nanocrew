import { expect, test } from 'bun:test';

import { newWorkplace, startsFrom, workplaceChanges } from '@/lib/coding';

test('it says who works, and what that starts from', () => {
    const shop = { agent: 'claude', repository: 'mara/shop', branch: null } as const;

    expect(startsFrom(shop)).toBe('Claude Code, in mara/shop');
    expect(startsFrom({ ...shop, agent: 'codex', branch: 'next' })).toBe(
        'Codex, in mara/shop, from next',
    );
    expect(startsFrom({ ...shop, session: 'the cart' })).toBe(
        'Claude Code, in mara/shop: the cart',
    );
});

test('a card says all of a new code workplace, also what the nano left out', () => {
    expect(newWorkplace({ name: 'Shop', coding_agent: 'codex', repository: 'mara/shop' })).toEqual({
        Agent: 'Codex',
        Repository: 'mara/shop',
        'Starts from': 'The repository’s default branch',
        'Who may use it': 'All your nanos',
        'Asks you': 'Before each task',
        'Follows pull requests': 'Only when you ask',
    });

    const asked = { only_nanos: ['Ada', 'Pip'], asks_before_each_task: false, branch: 'next' };
    const follows = { follows_pull_requests: true };
    expect(newWorkplace({ ...asked, ...follows, coding_agent: 'emacs', note: 'The shop' })).toEqual(
        {
            Agent: 'emacs',
            Repository: '',
            'Starts from': 'next',
            'What nanos should know': 'The shop',
            'Who may use it': 'Only Ada, Pip',
            'Asks you': 'Never before a task',
            'Follows pull requests': 'Fixes them up to three times in a row',
        },
    );
});

test('a card says only what a change to a code workplace changes', () => {
    expect(workplaceChanges({ workplace: 'Shop', only_nanos: [], all_nanos: false })).toEqual({});
    expect(workplaceChanges({ branch: '', all_nanos: true, asks_before_each_task: true })).toEqual({
        'Starts from': 'The repository’s default branch',
        'Who may use it': 'All your nanos',
        'Asks you': 'Before each task',
    });
    expect(workplaceChanges({ new_name: 'Web', coding_agent: 'grok', note: ' ' })).toEqual({
        'New name': 'Web',
        Agent: 'Grok Build',
        'What nanos should know': 'Nothing',
    });
    expect(workplaceChanges({ follows_pull_requests: false })).toEqual({
        'Follows pull requests': 'Only when you ask',
    });
});
