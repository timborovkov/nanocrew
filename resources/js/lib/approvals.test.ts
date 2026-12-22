import { describe, expect, test } from 'bun:test';

import { question, reasons, ruleScope } from '@/lib/approvals';
import type { Question } from '@/lib/types';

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
