import { describe, expect, test } from 'bun:test';

import {
    alsoHeld,
    cardOf,
    covered,
    offered,
    question,
    reasons,
    ruleScope,
    ruleSite,
    stricter,
} from '@/lib/approvals';
import type { Card, Question, ToolUse } from '@/lib/types';

const asked = (tool: string, reason: string | null = null): Question => ({
    id: tool,
    tool,
    arguments: {},
    reason,
    entry: null,
    outdated: false,
    lent: false,
});

describe('question', () => {
    test('names what is asked, and how many', () => {
        expect(question([asked('run_command')])).toBe('Run this command?');

        const shown = {
            ...asked('run_command'),
            arguments: { command: 'npm start', on_desktop: true },
        };
        expect(question([shown])).toBe('Run this command on its desktop?');
        expect(question([shown, asked('run_command')])).toBe('Run these 2 commands?');
        expect(question([asked('open_page')])).toBe('Open this page?');
        expect(question([asked('made_up')])).toBe('Allow this?');
        expect(question([asked('remember')])).toBe('Allow this change to memory?');
        expect(question([asked('remember'), asked('run_command')])).toBe('Allow these 2 actions?');
    });
});

describe('for a connected tool', () => {
    const notes = {
        id: 3,
        slug: 'notes',
        name: 'My notes',
        app: null,
        needs_sign_in: false,
        to_review: {},
    };

    test('the question names the tool and its server', () => {
        expect(question([asked('notes__find_page')], [notes])).toBe('Use “Find page” on My notes?');
        expect(question([asked('gone__find')], [notes])).toBe('Use “Find” on gone?');
    });

    test('an email is asked about as one, unless its tool is new', () => {
        const email = (tool: string) => ({
            ...asked(tool),
            arguments: { to: 'bo@example.org', subject: 'Lunch', body: 'Hi' },
        });
        const unseen = { ...notes, to_review: { notes__send_email: 'new' as const } };

        expect(question([email('notes__send_email')], [notes])).toBe(
            'Send this email with My notes?',
        );
        expect(question([email('notes__create_draft')], [notes])).toBe(
            'Save this draft with My notes?',
        );
        expect(question([email('notes__send_email')], [unseen])).toBe(
            'Use “Send email” on My notes?',
        );
    });

    test('“Always allow” says exactly which tool it covers', () => {
        const { name, scope } = offered({ kind: 'connected', value: 'notes__find_page' }, [notes]);

        expect(name).toBe('Find page on My notes');
        expect(scope).toContain('(notes__find_page)');
        expect(scope).toContain('if the tool changes');
        expect(scope).toContain('under Apps');
        expect(scope).toContain('when a nano that can’t use it asks one that can');
        expect(offered({ kind: 'site', value: 'a.test' }, [notes]).scope).toContain('Approvals');

        const login = offered({ kind: 'login', value: 'https://accounts.a.test' }, [notes]);
        expect(login.name).toBe('sign in on accounts.a.test');
        expect(login.scope).toContain('Every nano that may use this login');
        expect(login.scope).toContain('Keychain');
    });
});

test('a yes covers the rest of a request only if every call on the card says so', () => {
    const deletes = (covers: string | null, list = 1): Question => ({
        ...asked('delete_records'),
        list: { title: 'Delete 1 record', what: '- “A”', covers, list },
    });

    expect(covered([deletes('More\u202E'), deletes('More\u202E')])).toEqual(['More⟨U+202E⟩']);
    expect(covered([deletes('More'), deletes(null)])).toEqual([]);
    expect(covered([deletes('More'), asked('run_command')])).toEqual([]);
    expect(covered([deletes('More'), deletes('More', 2)])).toEqual([]);
});

test('the stricter mode leaves more to the owner', () => {
    expect(stricter('never', 'ask')).toBe('ask');
    expect(stricter('auto', 'never')).toBe('auto');
    expect(stricter('never', 'never')).toBe('never');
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

test('cardOf finds the card of a call without a result', () => {
    const use: ToolUse = {
        key: '12-1',
        run_id: 1,
        id: 'a',
        tool: 'remember',
        arguments: {},
        output: null,
        failed: false,
        denied: false,
    };

    const card = (id: number): Card => ({
        message_id: id,
        person: null,
        questions: [asked('run_command')],
        offer: null,
        errand: null,
    });

    expect(cardOf(use, [card(1), card(12)])?.message_id).toBe(12);
    expect(cardOf(use, [card(1)])).toBeUndefined();
    expect(cardOf({ ...use, output: { kind: 'text', value: '' } }, [card(12)])).toBeUndefined();
});

test('alsoHeld says what Deny covers', () => {
    expect(alsoHeld(1)).toContain('One more action');
    expect(alsoHeld(2)).toContain('2 more actions');
});
