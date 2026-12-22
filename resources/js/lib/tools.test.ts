import { describe, expect, test } from 'bun:test';

import { describeTool, workspacePath } from '@/lib/tools';
import type { ToolUse } from '@/lib/types';

const use = (tool: string, input: Record<string, unknown>, value?: unknown): ToolUse => ({
    key: 'a',
    id: 'a',
    tool,
    arguments: input,
    output:
        value === undefined ? null : { kind: typeof value === 'string' ? 'text' : 'json', value },
    failed: false,
    denied: false,
});

describe('describeTool', () => {
    test('shows what will be written before it is allowed', () => {
        expect(describeTool(use('write_file', { path: 'a.md', content: 'Hello' }))).toMatchObject({
            title: 'Write /workspace/a.md',
            input: 'Hello',
        });
        expect(
            describeTool(use('edit_file', { path: 'a.md', old: 'one\ntwo', new: 'three' })).input,
        ).toBe('- one\n- two\n+ three');
    });

    test('shows how a command ended', () => {
        const ended = { exit_code: 2, output: 'oops\n', truncated: false };

        expect(describeTool(use('run_command', { command: 'ls' }, ended))).toMatchObject({
            title: 'ls',
            command: true,
            output: 'oops',
            exitCode: 2,
        });
    });

    test('shows the page something led to', () => {
        const page = { address: 'https://example.com/', title: 'Example', text: 'Hi' };

        expect(describeTool(use('click', { label: 'More' }, { page }))).toMatchObject({
            title: 'Click “More”',
            output: 'https://example.com/\nExample\nHi',
        });
    });

    test('copes with arguments and results of the wrong shape', () => {
        for (const tool of ['run_command', 'list_files', 'click', 'take_screenshot', 'mystery']) {
            expect(describeTool(use(tool, { command: 4, label: null }, 'It failed')).output).toBe(
                'It failed',
            );
            expect(typeof describeTool(use(tool, {}, [1])).title).toBe('string');
        }
    });

    test('hides the result of something the owner turned down', () => {
        const denied = { ...use('open_page', { address: 'https://a.test' }, 'No'), denied: true };

        expect(describeTool(denied).output).toBe('');
    });
});

test('workspacePath accepts every way a nano writes a path', () => {
    for (const path of ['', '.', '/workspace', '/workspace/']) {
        expect(workspacePath(path)).toBe('/workspace');
    }

    for (const path of ['a/b', './a/b', '/workspace/a/b']) {
        expect(workspacePath(path)).toBe('/workspace/a/b');
    }
});
