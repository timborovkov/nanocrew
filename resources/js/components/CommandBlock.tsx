import type { ToolOutput } from '@/lib/turn';

export interface Used {
    kind: 'used';
    id: string;
    tool: string;
    arguments: Record<string, string>;
    output: ToolOutput | null;
    failed: boolean;
    denied: boolean;
}

interface CommandOutput {
    exit_code: number | null;
    output: string;
    truncated: boolean;
}

export default function CommandBlock({ entry, waiting }: { entry: Used; waiting: boolean }) {
    if (entry.tool === 'remember') {
        return (
            <p className="border-l-2 border-line pl-3 text-muted">
                {entry.failed ? 'Couldn’t save to memory: ' : 'Remembered: '}
                {entry.arguments.fact}
            </p>
        );
    }

    return (
        <figure className="overflow-hidden rounded-md bg-ink font-mono text-sm text-white">
            <figcaption className="flex justify-between gap-4 px-4 py-3">
                <code className="min-w-0 break-words whitespace-pre-wrap">
                    <span className="text-white/50 select-none">$ </span>
                    {entry.arguments.command ?? entry.tool}
                </code>
                <span className="shrink-0 text-white/70">{status(entry, waiting)}</span>
            </figcaption>
            {outputText(entry) && (
                <pre className="max-h-72 overflow-auto border-t border-white/15 px-4 py-3 whitespace-pre-wrap text-white/85">
                    {outputText(entry)}
                </pre>
            )}
        </figure>
    );
}

function status(entry: Used, waiting: boolean): string {
    if (waiting) {
        return 'waiting for you';
    }

    if (entry.denied) {
        return 'not run';
    }

    if (entry.failed) {
        return 'failed';
    }

    if (!entry.output) {
        return 'running';
    }

    const result = entry.output.value as CommandOutput;

    if (result.exit_code === null) {
        return 'stopped early';
    }

    return result.exit_code === 0 ? 'done' : `exit ${result.exit_code}`;
}

function outputText(entry: Used): string {
    if (!entry.output || entry.denied) {
        return '';
    }

    return entry.output.kind === 'json'
        ? (entry.output.value as CommandOutput).output.trimEnd()
        : String(entry.output.value);
}
