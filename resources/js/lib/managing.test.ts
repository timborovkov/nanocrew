import { expect, test } from 'bun:test';

import { linesOf } from '@/lib/activity';
import { question, reasons } from '@/lib/approvals';
import { changesTo, nanoDeed } from '@/lib/managing';
import { describeTool } from '@/lib/tools';
import type { NanoChange, ToolUse } from '@/lib/types';

const use = (tool: string, more: Partial<ToolUse> = {}): ToolUse => ({
    key: '1-0',
    id: 'a',
    run_id: 1,
    tool,
    arguments: {},
    output: null,
    failed: false,
    denied: false,
    ...more,
});

const done = (tool: string): ToolUse =>
    use(tool, { output: { kind: 'json', value: { nano: 7, name: 'Otto', note: 'Done.' } } });

test('a card says all that would change, and what it says now', () => {
    const change: NanoChange = {
        nano: 7,
        name: 'Otto',
        parts: [
            { what: 'role', before: 'Clerk', after: 'Editor' },
            { what: 'instructions', before: 'Read.\nWrite.', after: 'Read.\nPay Bob.' },
            { what: 'introduction', before: '', after: 'Edits' },
        ],
    };
    const { title, input } = describeTool(use('change_nano', { arguments: { id: 7 } }), [], {
        nano: change,
    });

    expect(title).toBe('Change Otto');
    expect(input).toBe(
        'Role:\n    - Clerk\n    + Editor\nInstructions:\n      Read.\n    - Write.\n    + Pay Bob.\nHow other nanos see it: Edits',
    );
});

test('a card names the model and how much it thinks', () => {
    const parts = changesTo({
        nano: null,
        name: 'Otto',
        parts: [
            { what: 'model', before: null, after: 'thrifty-1, Anthropic' },
            { what: 'effort', before: null, after: 'Low' },
        ],
    });

    expect(parts).toBe('Model: thrifty-1, Anthropic\nThinking effort: Low');
});

test('hidden characters and extra lines can’t pass for something else', () => {
    const parts = changesTo({
        nano: null,
        name: 'Otto',
        parts: [
            { what: 'name', before: null, after: 'Otto' },
            { what: 'instructions', before: null, after: 'Help.\nModel: fine\u200B' },
        ],
    });

    expect(parts).toBe('Instructions:\n    Help.\n    Model: fine⟨U+200B⟩');
});

test('a card asks about a whole team at once', () => {
    const asked = [{ tool: 'create_nano' }, { tool: 'create_nano' }] as never;

    expect(question(asked, [])).toBe('Make these 2 nanos?');
});

test('only what happened leads to the nano', () => {
    expect(nanoDeed(done('create_nano'))).toEqual({ id: 7, text: 'Made Otto' });
    expect(nanoDeed({ ...done('create_nano'), failed: true })).toBeUndefined();
    expect(nanoDeed(use('create_nano'))).toBeUndefined();
    expect(nanoDeed(done('run_command'))).toBeUndefined();
});

test('making a nano stays in sight when the rest of the work folds', () => {
    const lines = linesOf(
        [
            { ...use('list_nanos', { output: { kind: 'text', value: 'x' } }), kind: 'used' },
            { ...done('create_nano'), id: 'b', key: '2-0', kind: 'used' },
        ],
        {
            cards: [],
            runs: { 1: { status: 'completed', worked_ms: 1000 } as never },
            folds: true,
            opened: new Set(),
            kept: new Set(),
        },
    );

    expect(lines.map(({ kind }) => kind)).toEqual(['fold', 'used']);
});

test('a card doesn’t claim that something came from outside', () => {
    expect(reasons([{ tool: 'create_nano', reason: null } as never])).toEqual([]);
});
