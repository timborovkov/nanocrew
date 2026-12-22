import Screenshot from '@/components/Screenshot';
import { describeTool, lineCount } from '@/lib/tools';
import type { ToolView } from '@/lib/tools';
import type { ToolUse } from '@/lib/types';

interface Props {
    nanoId: number;
    use: ToolUse;
    waiting: boolean;
    /** Whether the nano is still at it. A call left without a result is over once it stops. */
    working: boolean;
}

export default function ToolBlock({ nanoId, use, waiting, working }: Props) {
    const view = describeTool(use);

    if (use.tool === 'remember') {
        return (
            <p className="border-l-2 pl-3 text-body text-muted-foreground">
                {use.failed ? 'Couldn’t save to memory: ' : 'Remembered: '}
                {view.title}
            </p>
        );
    }

    const lines = lineCount(view.input ?? '');

    return (
        <figure className="overflow-hidden rounded-xl border bg-card font-mono text-body-sm">
            <figcaption className="flex justify-between gap-4 px-4 py-3">
                <code className="min-w-0 break-words whitespace-pre-wrap">
                    {view.command && <span className="text-faint-foreground select-none">$ </span>}
                    {view.title}
                    {lines && <span className="text-muted-foreground"> ({lines})</span>}
                </code>
                <span className="shrink-0 text-muted-foreground">
                    {statusOf(use, view, waiting, working)}
                </span>
            </figcaption>
            {view.input && (
                <pre className="max-h-72 overflow-auto border-t px-4 py-3 break-words whitespace-pre-wrap">
                    {view.input}
                </pre>
            )}
            {view.screenshot && (
                <Screenshot
                    nanoId={nanoId}
                    id={view.screenshot}
                    className="max-h-96 border-t bg-muted"
                />
            )}
            {view.output && (
                <pre className="max-h-72 overflow-auto border-t px-4 py-3 break-words whitespace-pre-wrap text-muted-foreground">
                    {view.output}
                </pre>
            )}
        </figure>
    );
}

function statusOf(use: ToolUse, view: ToolView, waiting: boolean, working: boolean): string {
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

    if (view.exitCode === null) {
        return 'stopped early';
    }

    return view.exitCode ? `exit ${view.exitCode}` : 'done';
}
