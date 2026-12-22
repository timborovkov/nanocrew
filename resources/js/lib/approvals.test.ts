import { describe, expect, test } from 'bun:test';

import { alsoHeld, isHeld, question, reasons, ruleScope, ruleSite } from '@/lib/approvals';
import type { Question, ToolUse } from '@/lib/types';

const asked = (tool: string, reason: string | null = null): Question => ({
    id: tool,
    tool,
    arguments: {},
    reason,
    entry: null,
});

describe('question', () => {
    test('names what is asked, and how many', () => {
        expect(question([asked('run_command')])).toBe('Run this command?');
        expect(question([asked('remember')])).toBe('Allow this change to memory?');
        expect(question([asked('remember'), asked('run_command')])).toBe('Allow these 2 actions?');
    });
});

describe('reasons', () => {
    test('are given once each, with nothing hidden', () => {
        const command = asked('run_command', 'Look\u202E here.');

        expect(reasons([command, command, asked('click')])).toEqual(['Look⟨U+202E⟩ here.']);
        expect(reasons([asked('remember')])[0]).toContain('from outside');
    });
});

describe('ruleScope', () => {
    test('says how much allowing commands allows', () => {
        const scope = ruleScope({ kind: 'tool', value: 'run_command', effect: 'allow' });

        expect(scope).toContain('Every nano');
        expect(scope).toContain('any command');
        expect(scope).toContain('delete');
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

    expect(isHeld(use, { approvals_in: 12 })).toBe(true);
    expect(isHeld(use, { approvals_in: 1 })).toBe(false);
    expect(isHeld(use, { approvals_in: null })).toBe(false);
    expect(isHeld({ ...use, output: { kind: 'text', value: '' } }, { approvals_in: 12 })).toBe(
        false,
    );
});

test('alsoHeld says what Deny covers', () => {
    expect(alsoHeld(1)).toContain('One more action');
    expect(alsoHeld(2)).toContain('2 more actions');
});
