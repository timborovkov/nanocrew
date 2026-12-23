import Screenshot from '@/components/Screenshot';
import {
    describeTool,
    lineCount,
    memoryNote,
    wasStopped,
    whileRunning,
    whyNotRun,
} from '@/lib/tools';
import type { ToolView } from '@/lib/tools';
import type { Question, Service, ToolUse } from '@/lib/types';

interface Props {
    nanoId: number;
    use: ToolUse;
    services: Service[];
    /** Set while its owner has to answer it. */
    asked?: Question;
    /** Whether it waits because something else in its step does. */
    held: boolean;
    /** Whether the nano is still at it. A call left without a result is over once it stops. */
    working: boolean;
    startingComputer: boolean;
}

export default function ToolBlock({
    nanoId,
    use,
    services,
    asked,
    held,
    working,
    startingComputer,
}: Props) {
    const view = describeTool(use, services, asked?.entry);
    const note = asked || held ? undefined : memoryNote(use);

    if (note) {
        return <p className="my-1 border-l-2 pl-3 text-body text-muted-foreground">{note}</p>;
    }

    const lines = lineCount(view.input ?? '');

    return (
        <figure className="w-full max-w-[39rem] shrink-0 overflow-hidden rounded-2xl border bg-card font-mono text-body-sm">
            <figcaption className="flex justify-between gap-4 px-4 py-3">
                <code className="min-w-0 break-words whitespace-pre-wrap">
                    {view.command && <span className="text-faint-foreground select-none">$ </span>}
                    {view.title}
                    {lines && <span className="text-muted-foreground"> ({lines})</span>}
                    {(asked || held) && view.call && (
                        <span className="block text-muted-foreground">{view.call}</span>
                    )}
                </code>
                <span className="shrink-0 text-muted-foreground">
                    {asked
                        ? 'waiting for you'
                        : held
                          ? 'waiting'
                          : statusOf(use, view, working, startingComputer)}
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

function statusOf(
    use: ToolUse,
    view: ToolView,
    working: boolean,
    startingComputer: boolean,
): string {
    const reason = whyNotRun(use);

    if (reason) {
        return reason;
    }

    if (wasStopped(use)) {
        return 'stopped';
    }

    if (use.failed) {
        return 'failed';
    }

    if (!use.output) {
        return working ? whileRunning(use, startingComputer) : 'stopped';
    }

    if (view.exitCode === null) {
        return 'stopped early';
    }

    return view.exitCode ? `exit ${view.exitCode}` : 'done';
}
