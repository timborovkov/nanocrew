import { describe, expect, test } from 'bun:test';

import { alsoHeld, isHeld, offered, question, reasons, ruleScope, ruleSite } from '@/lib/approvals';
import type { Question, ToolUse } from '@/lib/types';

const asked = (tool: string, reason: string | null = null): Question => ({
    id: tool,
    tool,
    arguments: {},
    reason,
    entry: null,
    outdated: false,
});

describe('question', () => {
    test('names what is asked, and how many', () => {
        expect(question([asked('run_command')])).toBe('Run this command?');
        expect(question([asked('open_page')])).toBe('Open this page?');
        expect(question([asked('made_up')])).toBe('Allow this?');
        expect(question([asked('remember')])).toBe('Allow this change to memory?');
        expect(question([asked('remember'), asked('run_command')])).toBe('Allow these 2 actions?');
    });
});

describe('for a connected tool', () => {
    const notes = { id: 3, slug: 'notes', name: 'My notes', needs_sign_in: false, to_review: {} };

    test('the question names the tool and its server', () => {
        expect(question([asked('notes__find_page')], [notes])).toBe('Use “Find page” on My notes?');
        expect(question([asked('gone__find')], [notes])).toBe('Use “Find” on gone?');
    });

    test('“Always allow” says exactly which tool it covers', () => {
        const { name, scope } = offered({ kind: 'connected', value: 'notes__find_page' }, [notes]);

        expect(name).toBe('Find page on My notes');
        expect(scope).toContain('(notes__find_page)');
        expect(scope).toContain('if the tool changes');
        expect(scope).toContain('under Connections');
        expect(offered({ kind: 'site', value: 'a.test' }, [notes]).scope).toContain('Approvals');
    });
});

describe('reasons', () => {
    test('are given once each, with nothing hidden', () => {
        const command = asked('run_command', 'Look\u202E here.');

        expect(reasons([command, command, asked('click')])).toEqual(['Look⟨U+202E⟩ here.']);
        expect(reasons([asked('remember')])[0]).toContain('from outside');
        expect(reasons([asked('create_routine')])[0]).toContain('something you want done');
    });
});

describe('ruleScope', () => {
    test('says how much allowing commands allows', () => {
        const scope = ruleScope({ kind: 'tool', value: 'run_command', effect: 'allow' });

        expect(scope).toContain('Every nano');
        expect(scope).toContain('any command');
        expect(scope).toContain('delete');
    });

    test('says that Never ask skips a rule to ask', () => {
        for (const kind of ['site', 'tool'] as const) {
            expect(ruleScope({ kind, value: 'a.test', effect: 'ask' })).toContain('Never ask');
        }
    });

    test('promises to ask before a site is read, however the nano got there', () => {
        const scope = (value: string) => ruleScope({ kind: 'site', value, effect: 'ask' });

        expect(scope('a.test')).toContain('before a nano reads, clicks or types on a.test or');
        expect(scope('*.a.test')).toContain('on sites under a.test.');
    });
});

test('ruleSite shows the site that will be saved', () => {
    const cases = [
        ['example.com:80', 'example.com', 'example.com'],
        ['example.com:443', 'example.com', 'example.com'],
        ['http://example.com:80/a', 'example.com', 'example.com'],
        ['example.com:8443', 'example.com:8443', 'example.com'],
        [' HTTPS://WWW.Example.com./a?b ', 'www.example.com', 'www.example.com'],
        ['bücher.test', 'xn--bcher-kva.test', 'xn--bcher-kva.test'],
        ['[::ffff:10.1.2.3]', '10.1.2.3', '10.1.2.3'],
        ['[::1]:3000', '[::1]:3000', '[::1]'],
        ['*.example.com', undefined, undefined],
        ['a!b.example.com', undefined, undefined],
        ['ftp://example.com', undefined, undefined],
        ['two words', undefined, undefined],
        ['', undefined, undefined],
    ] as const;

    for (const [typed, allowed, blocked] of cases) {
        expect(ruleSite(typed, 'allow')).toBe(allowed);
        expect(ruleSite(typed, 'block')).toBe(blocked);
        expect(ruleSite(typed, 'ask')).toBe(blocked);
    }
});

test('isHeld is about calls without a result in the step that waits', () => {
    const use: ToolUse = {
        key: '12-1',
        id: 'a',
        tool: 'remember',
        arguments: {},
        output: null,
        failed: false,
        denied: false,
    };

    const open = { approvals_in: 12, approvals: [asked('run_command')], waiting_for: null };

    expect(isHeld(use, open)).toBe(true);
    expect(isHeld(use, { ...open, approvals_in: 1 })).toBe(false);
    expect(isHeld({ ...use, output: { kind: 'text', value: '' } }, open)).toBe(false);
    // Without a card it's running, or it was stopped...
    expect(isHeld(use, { ...open, approvals: [] })).toBe(false);
    // Someone else has the card...
    expect(isHeld(use, { ...open, approvals: [], waiting_for: 'Ben' })).toBe(true);
});

test('alsoHeld says what Deny covers', () => {
    expect(alsoHeld(1)).toContain('One more action');
    expect(alsoHeld(2)).toContain('2 more actions');
});
