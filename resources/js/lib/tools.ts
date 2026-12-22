import { reveal } from '@/lib/reveal';
import { describeWhen } from '@/lib/schedules';
import type { ToolUse } from '@/lib/types';

const LINES_ON_SCREEN = 12;

export interface ToolView {
    /** What it's doing, in a few words. */
    title: string;
    /** Whether the title is a shell command. */
    command?: boolean;
    /** What it wants to write, so its owner can check before saying yes. */
    input?: string;
    /** What came back. */
    output?: string;
    /** How the command ended, or `null` if it was cut short. */
    exitCode?: number | null;
    /** The ID of the screenshot it took. */
    screenshot?: number;
}

/** Describe a tool call for the chat. A model writes the arguments, so they can be anything. */
export function describeTool(use: ToolUse): ToolView {
    // Its owner decides from this, so nothing in it may stay hidden...
    const text = (name: string) => reveal(asText(use.arguments[name]));
    const output = use.output && !use.denied ? use.output.value : undefined;
    const result = asRecord(output);
    // Failures, and tools that only return a sentence, come back as text...
    const plain = asText(output).trimEnd();

    switch (use.tool) {
        case 'run_command':
            return {
                title: text('command') || use.tool,
                command: true,
                output: asText(result.output).trimEnd() || plain,
                exitCode: result.exit_code as number | null | undefined,
            };
        case 'remember':
            return { title: `Remember: ${text('fact')}`, output: plain };
        case 'correct_memory':
            return { title: `Correct its memory: ${text('fact')}`, output: plain };
        case 'forget_memory':
            return { title: 'Forget an entry in its memory', output: plain };
        case 'list_files':
            return {
                title: `Look in ${workspacePath(text('folder'))}`,
                output: listing(result.entries) || plain,
            };
        case 'read_file':
            return { title: `Read ${workspacePath(text('path'))}`, output: plain };
        case 'write_file':
            return {
                title: `Write ${workspacePath(text('path'))}`,
                input: text('content'),
                output: use.failed ? plain : '',
            };
        case 'edit_file':
            return {
                title: `Edit ${workspacePath(text('path'))}`,
                input: [...marked('- ', text('old')), ...marked('+ ', text('new'))].join('\n'),
                output: use.failed ? plain : '',
            };
        case 'open_page':
            return { title: `Open ${text('address')}`, output: page(result.page) || plain };
        case 'read_page':
            return { title: 'Read the open page', output: page(result.page) || plain };
        case 'click':
            return {
                title: `On ${site(text('site'))}: click “${text('label')}”`,
                output: page(result.page) || plain,
            };
        case 'type_text':
            return {
                title: `On ${site(text('site'))}: type in “${text('label')}”${use.arguments.submit === true ? ' and press Enter' : ''}`,
                input: text('text'),
                output: page(result.page) || plain,
            };
        case 'take_screenshot':
            return {
                title: 'Take a screenshot',
                output: plain,
                screenshot: typeof result.screenshot === 'number' ? result.screenshot : undefined,
            };
        case 'create_routine':
            return {
                title: `Set up a routine: ${text('name')}\n${reveal(describeWhen(use.arguments.when))}`,
                input: text('instruction'),
                output: nextRun(result) || plain,
            };
        case 'change_routine':
            return {
                title: [
                    `Change the routine “${text('current_name')}”`,
                    ...routineChanges(use.arguments),
                ].join('\n'),
                input: text('instruction'),
                output: nextRun(result) || plain,
            };
        case 'delete_routine':
            return { title: `Delete the routine “${text('name')}”`, output: plain };
        case 'list_routines':
            return {
                title: 'Look at its routines',
                output: routineNames(result.routines) || plain,
            };
        default:
            return {
                title: reveal(use.tool),
                output: plain || (output ? JSON.stringify(output, null, 2) : ''),
            };
    }
}

/** One line for a memory tool that needs no answer. Undefined for any other tool. */
export function memoryNote(use: ToolUse): string | undefined {
    const text = (name: string) => reveal(asText(use.arguments[name]));

    switch (use.tool) {
        case 'remember':
            return `${use.failed ? 'Couldn’t save to memory' : 'Remembered'}: ${text('fact')}`;
        case 'correct_memory':
            return `${use.failed ? 'Couldn’t correct its memory' : 'Corrected its memory'}: ${text('fact')}`;
        case 'forget_memory':
            return use.failed
                ? 'Couldn’t forget an entry.'
                : reveal(asText(use.output?.value)) || 'Forgetting an entry';
        case 'recall_memory':
            return `Searched its memory for “${text('query')}”`;
        default:
            return undefined;
    }
}

/** A path the way the nano's own shell would write it. */
export function workspacePath(path: string): string {
    const inside = path.replace(/^\/workspace(?=\/|$)/, '').replace(/^(\.?\/)+/, '');

    return inside === '' || inside === '.' ? '/workspace' : `/workspace/${inside}`;
}

/** The part of an address that the server holds the browser to. It goes first, before a page's words. */
function site(address: string): string {
    const known = /^https?:/i.test(address) && URL.canParse(address);

    return known ? new URL(address).origin : address || 'an unknown site';
}

/** How long something is, when there's more of it than fits on screen. */
export function lineCount(text: string): string | null {
    const lines = text.replace(/\n$/, '').split('\n').length;

    return lines > LINES_ON_SCREEN ? `${lines.toLocaleString('en')} lines` : null;
}

function page(value: unknown): string {
    const { address, title, text, dismissed } = asRecord(value);

    return [
        asText(address),
        asText(title),
        dismissed ? `Closed a pop-up: ${asText(dismissed)}` : '',
        asText(text),
    ]
        .filter(Boolean)
        .join('\n');
}

function listing(entries: unknown): string {
    if (!Array.isArray(entries)) {
        return '';
    }

    return entries.length === 0
        ? 'Nothing here.'
        : entries
              .map(asRecord)
              .map(({ name, kind }) => `${asText(name)}${kind === 'folder' ? '/' : ''}`)
              .join('\n');
}

function routineChanges({ name, when, active }: Record<string, unknown>): string[] {
    const changes = [];

    if (typeof name === 'string') {
        changes.push(`New name: ${reveal(name)}`);
    }

    if (when !== undefined && when !== null) {
        changes.push(reveal(describeWhen(when)));
    }

    if (typeof active === 'boolean') {
        changes.push(active ? 'Start it again' : 'Pause it');
    }

    return changes;
}

function nextRun({ active, next_run: next }: Record<string, unknown>): string {
    if (typeof next === 'string') {
        return `Next run: ${next.replace(/(\d)T(\d)/, '$1 $2')}`;
    }

    return active === false ? 'Paused' : '';
}

function routineNames(routines: unknown): string {
    if (!Array.isArray(routines)) {
        return '';
    }

    return routines.length === 0
        ? 'None yet.'
        : routines
              .map(asRecord)
              .map(({ name, when }) => `${asText(name)}: ${describeWhen(when)}`)
              .join('\n');
}

function marked(mark: string, text: string): string[] {
    return text === '' ? [] : text.split('\n').map((line) => mark + line);
}

function asText(value: unknown): string {
    return typeof value === 'string' ? value : '';
}

function asRecord(value: unknown): Record<string, unknown> {
    return typeof value === 'object' && value !== null ? (value as Record<string, unknown>) : {};
}
