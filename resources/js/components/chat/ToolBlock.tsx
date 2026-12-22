import type { ToolUse } from '@/lib/types';

interface CommandOutput {
    exit_code: number | null;
    output: string;
    truncated: boolean;
}

interface Props {
    use: ToolUse;
    waiting: boolean;
    /** Whether the nano is still at it. A call left without a result is over once it stops. */
    working: boolean;
}

export default function ToolBlock({ use, waiting, working }: Props) {
    const note = memoryNote(use);

    if (note) {
        return <p className="my-1 border-l-2 pl-3 text-body text-muted-foreground">{note}</p>;
    }

    const output = outputText(use);

    return (
        <figure className="w-full max-w-[39rem] shrink-0 overflow-hidden rounded-2xl border bg-card font-mono text-body-sm">
            <figcaption className="flex justify-between gap-4 px-4 py-3">
                <code className="min-w-0 break-words whitespace-pre-wrap">
                    <span className="text-faint-foreground select-none">$ </span>
                    {argument(use, 'command') ?? use.tool}
                </code>
                <span className="shrink-0 text-muted-foreground">
                    {statusOf(use, waiting, working)}
                </span>
            </figcaption>
            {output && (
                <pre className="max-h-72 overflow-auto border-t px-4 py-3 whitespace-pre-wrap text-muted-foreground">
                    {output}
                </pre>
            )}
        </figure>
    );
}

/** One line for a memory tool. Undefined for any other tool. */
function memoryNote(use: ToolUse): string | undefined {
    const fact = argument(use, 'fact') ?? '';

    switch (use.tool) {
        case 'remember':
            return `${use.failed ? 'Couldn’t save to memory' : 'Remembered'}: ${fact}`;
        case 'correct_memory':
            return `${use.failed ? 'Couldn’t correct its memory' : 'Corrected its memory'}: ${fact}`;
        case 'forget_memory':
            return use.failed
                ? 'Couldn’t forget an entry.'
                : outputText(use) || 'Forgetting an entry';
        case 'recall_memory':
            return `Searched its memory for “${argument(use, 'query') ?? ''}”`;
        default:
            return undefined;
    }
}

/** A model writes the arguments, so they can be anything. */
function argument(use: ToolUse, name: string): string | undefined {
    const value = use.arguments[name];

    return typeof value === 'string' ? value : undefined;
}

function commandOutput({ output }: ToolUse): CommandOutput | null {
    return output?.kind === 'json' ? (output.value as CommandOutput) : null;
}

function statusOf(use: ToolUse, waiting: boolean, working: boolean): string {
    if (waiting) {
        return 'waiting for you';
    }

    if (use.denied) {
        return 'not run';
    }

    if (use.failed) {
        return 'failed';
    }

    if (!use.output) {
        return working ? 'running' : 'stopped';
    }

    const exitCode = commandOutput(use)?.exit_code;

    if (exitCode === null) {
        return 'stopped early';
    }

    return exitCode ? `exit ${exitCode}` : 'done';
}

function outputText(use: ToolUse): string {
    if (!use.output || use.denied) {
        return '';
    }

    return commandOutput(use)?.output.trimEnd() ?? String(use.output.value);
}
