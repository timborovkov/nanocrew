import { reveal } from '@/lib/reveal';
import type { Service, ToolUse } from '@/lib/types';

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
export function describeTool(use: ToolUse, services: Service[] = []): ToolView {
    // Its owner decides from this, so nothing in it may stay hidden...
    const text = (name: string) => reveal(asText(use.arguments[name]));
    const output = use.output && !use.denied ? use.output.value : undefined;
    const result = asRecord(output);
    // Failures, and tools that only return a sentence, come back as text...
    const plain = asText(output).trimEnd();

    const service = serviceCall(use.tool, services);

    if (service) {
        const returned = asText(result.result).trimEnd();

        return {
            title: `${service.name}: ${service.tool}`,
            input: readable(use.arguments),
            output: reveal(returned || plain),
        };
    }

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
        default:
            return {
                title: reveal(use.tool),
                output: plain || (output ? JSON.stringify(output, null, 2) : ''),
            };
    }
}

/** Which connected server a call goes to. Our own tools never have two underscores in a row. */
export function serviceCall(name: string, services: Service[]) {
    const at = name.indexOf('__');

    if (at < 1) {
        return undefined;
    }

    const slug = name.slice(0, at);
    const service = services.find((known) => known.slug === slug);

    return {
        // One that was removed since is only known by the name in the call...
        name: reveal(service?.name ?? slug),
        tool: reveal(name.slice(at + 2)),
        review: service?.to_review[name],
    };
}

/** Inputs as lines of `name: value`, with everything in them on screen. */
export function readable(input: Record<string, unknown>): string {
    return Object.entries(input)
        .map(([name, value]) => {
            const text = reveal(
                typeof value === 'string' ? value : (JSON.stringify(value, null, 2) ?? ''),
            );

            // Indented, so a value can't pass for another input...
            return text.includes('\n')
                ? `${reveal(name)}:\n${text.replace(/^/gm, '    ')}`
                : `${reveal(name)}: ${text}`;
        })
        .join('\n');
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

function marked(mark: string, text: string): string[] {
    return text === '' ? [] : text.split('\n').map((line) => mark + line);
}

function asText(value: unknown): string {
    return typeof value === 'string' ? value : '';
}

function asRecord(value: unknown): Record<string, unknown> {
    return typeof value === 'object' && value !== null ? (value as Record<string, unknown>) : {};
}
