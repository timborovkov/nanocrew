import { Link } from '@inertiajs/react';

import CopyButton from '@/components/chat/CopyButton';
import { Button } from '@/components/ui/button';
import { count, toDoText } from '@/lib/imports';
import type { Made, Outcome } from '@/lib/imports';
import { reveal } from '@/lib/reveal';

interface Props {
    outcome: Outcome;
    onRetry: () => void;
    onStartOver: () => void;
}

/** What came over, what didn't, and what's left to do. */
export default function ImportResult({ outcome, onRetry, onStartOver }: Props) {
    const { nanos, groups } = outcome;
    const made = nanos.filter(({ id }) => id !== null).length;
    const failed = [...nanos, ...groups].some(({ id }) => id === null);
    const toDo = toDoText(outcome);

    return (
        <div className="space-y-6">
            <div className="flex items-start justify-between gap-2">
                <div className="space-y-1">
                    <h2
                        tabIndex={-1}
                        ref={focus}
                        className="text-heading3 font-medium outline-none"
                    >
                        {made === 0
                            ? 'Nothing came over'
                            : `${count(made, 'nano is', 'nanos are')} here`}
                    </h2>
                    {toDo && (
                        <p className="text-body text-muted-foreground">
                            This list is only shown now, so copy it if you’ll do some of it later.
                        </p>
                    )}
                </div>
                {toDo && <CopyButton label="Copy what’s left to do" read={() => toDo} />}
            </div>
            <ul aria-label="Nanos" className="divide-y rounded-xl border">
                {nanos.map((nano) => (
                    <Entry key={nano.key} made={nano} at="/nanos" />
                ))}
            </ul>
            {groups.length > 0 && (
                <section aria-labelledby="made-groups" className="space-y-2">
                    <h3 id="made-groups" className="text-body-lg font-medium">
                        Groups
                    </h3>
                    <ul className="divide-y rounded-xl border">
                        {groups.map((group) => (
                            <Entry key={group.key} made={group} at="/groups" />
                        ))}
                    </ul>
                </section>
            )}
            <div className="flex flex-wrap gap-2">
                {failed && <Button onClick={onRetry}>Look at it again</Button>}
                <Button variant="secondary" onClick={onStartOver}>
                    Import more
                </Button>
            </div>
        </div>
    );
}

function focus(heading: HTMLHeadingElement | null) {
    heading?.focus();
}

function Entry({ made: { id, name, problem, to_do: toDo }, at }: { made: Made; at: string }) {
    return (
        <li className="space-y-2 p-4 wrap-anywhere">
            {id === null ? (
                <p className="text-body font-medium">{reveal(name)}</p>
            ) : (
                <Link
                    href={`${at}/${id}`}
                    className="text-body font-medium underline underline-offset-4"
                >
                    {reveal(name)}
                </Link>
            )}
            {problem && <p className="text-body-sm text-destructive">{problem}</p>}
            {toDo.length > 0 && (
                <ul className="list-disc space-y-1 pl-4 text-body-sm">
                    {toDo.map((task) => (
                        <li key={task}>{reveal(task)}</li>
                    ))}
                </ul>
            )}
        </li>
    );
}
