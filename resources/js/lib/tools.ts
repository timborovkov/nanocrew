import { languageOf } from '@/lib/highlight';
import { reveal } from '@/lib/reveal';
import { describeWhen } from '@/lib/schedules';
import type { MemoryEntry, ToolUse } from '@/lib/types';

const LINES_ON_SCREEN = 12;

export interface ToolView {
    /** What it's doing, in a few words. */
    title: string;
    /** Whether the title is a shell command. */
    command?: boolean;
    /** What it wants to write, so its owner can check before saying yes. */
    input?: string;
    /** What that is written in, if it's code. */
    inputLanguage?: string;
    /** What came back. */
    output?: string;
    /** What that is written in, if it's code. */
    outputLanguage?: string;
    /** How the command ended, or `null` if it was cut short. */
    exitCode?: number | null;
    /** The ID of the screenshot it took. */
    screenshot?: number;
}

/** Describe a tool call for the chat. A model writes the arguments, so they can be anything. */
export function describeTool(use: ToolUse, entry?: MemoryEntry | null): ToolView {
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
            return {
                title: `Save to ${memoryName(use.arguments.shared === true)}`,
                input: text('fact'),
                output: plain,
            };
        case 'correct_memory':
            return {
                title: entry ? `Correct ${memoryName(entry.shared)}` : 'Correct an entry in memory',
                input: [
                    ...marked('- ', reveal(entry?.text ?? '')),
                    ...marked('+ ', text('fact')),
                ].join('\n'),
                output: plain,
            };
        case 'forget_memory':
            return {
                title: entry
                    ? `Delete from ${memoryName(entry.shared)}`
                    : 'Delete an entry in memory',
                input: marked('- ', reveal(entry?.text ?? '')).join('\n'),
                output: plain,
            };
        case 'list_files':
            return {
                title: `Look in ${workspacePath(text('folder'))}`,
                output: listing(result.entries) || plain,
            };
        case 'read_file':
            return {
                title: `Read ${workspacePath(text('path'))}`,
                output: plain,
                outputLanguage: use.failed ? undefined : languageOf(text('path')),
            };
        case 'write_file':
            return {
                title: `Write ${workspacePath(text('path'))}`,
                input: text('content'),
                inputLanguage: languageOf(text('path')),
                output: use.failed ? plain : '',
            };
        case 'edit_file':
            return {
                title: `Edit ${workspacePath(text('path'))}`,
                input: [...marked('- ', text('old')), ...marked('+ ', text('new'))].join('\n'),
                inputLanguage: 'diff',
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

function memoryName(shared: boolean): string {
    return shared ? 'the memory all your nanos share' : 'its own memory';
}

/** One line for a memory tool that needs no answer. Undefined for any other tool. */
export function memoryNote(use: ToolUse): string | undefined {
    const text = (name: string) => reveal(asText(use.arguments[name]));
    const outcome = (done: string, failed: string, denied: string) =>
        use.denied ? denied : use.failed ? failed : done;

    switch (use.tool) {
        case 'remember':
            return `${outcome('Remembered', 'Couldn’t save to memory', 'Not saved to memory')}: ${text('fact')}`;
        case 'correct_memory':
            return `${outcome('Corrected its memory', 'Couldn’t correct its memory', 'Didn’t correct its memory')}: ${text('fact')}`;
        case 'forget_memory':
            return outcome(
                reveal(asText(use.output?.value)) || 'Forgetting an entry',
                'Couldn’t forget an entry.',
                'Didn’t forget an entry.',
            );
        case 'recall_memory':
            return `${outcome('Searched its memory', 'Couldn’t search its memory', 'Didn’t search its memory')} for “${text('query')}”`;
        default:
            return undefined;
    }
}

/**
 * Why a call never ran or finished, in a word or two, or nothing if it did. Goes by how the server starts its
 * answer to the nano.
 */
export function whyNotRun(use: ToolUse): string | undefined {
    if (!use.denied && !use.failed) {
        return undefined;
    }

    const answer = asText(use.output?.value);

    // What was cut off gets an answer once the nano is told to go on...
    if (answer.startsWith('Interrupted before finishing.')) {
        return 'stopped';
    }

    if (/^Your owner (already )?said no to /.test(answer)) {
        return 'denied';
    }

    if (answer.startsWith('Your owner blocked ')) {
        return 'blocked';
    }

    return use.denied || answer.startsWith('Your owner wants to be asked ') ? 'not run' : undefined;
}

/** Whether a call was cut off. Goes by what the server fills in for one without a result. */
export function wasStopped(use: ToolUse): boolean {
    return use.failed && asText(use.output?.value).startsWith('Interrupted before finishing.');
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
