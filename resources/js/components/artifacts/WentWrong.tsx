import { XIcon } from 'lucide-react';
import { useId, useState } from 'react';

import { Button } from '@/components/ui/button';
import { headingOf } from '@/lib/artifact-problems';
import type { Problem } from '@/lib/artifact-problems';
import { reveal } from '@/lib/reveal';

interface Props {
    problems: Problem[];
    nanoName: string;
    /** Write the message for it. Without this, the nano can't be asked. */
    onAsk?: () => void;
    onDismiss: () => void;
}

/** Says that something broke in an HTML artifact, and what its nano gets to know of that. */
export default function WentWrong({ problems, nanoName, onAsk, onDismiss }: Props) {
    const [isOpen, setIsOpen] = useState(false);
    const list = useId();
    const count = problems.length;

    if (count === 0) {
        return null;
    }

    return (
        <div className="shrink-0 border-t bg-card px-5 py-2 text-body print:hidden">
            <div className="flex items-center gap-1">
                <p role="status" className="min-w-0 flex-1 pr-1">
                    {count === 1 ? 'Something went wrong' : `${count} things went wrong`}
                </p>
                <Button
                    variant="ghost"
                    size="sm"
                    aria-expanded={isOpen}
                    aria-controls={list}
                    onClick={() => setIsOpen(!isOpen)}
                >
                    {isOpen ? 'Hide' : 'Details'}
                </Button>
                {onAsk && (
                    <Button variant="secondary" size="sm" onClick={onAsk}>
                        Ask to fix
                    </Button>
                )}
                <Button variant="ghost" size="icon" aria-label="Dismiss" onClick={onDismiss}>
                    <XIcon />
                </Button>
            </div>
            <div id={list} hidden={!isOpen} className="max-h-48 overflow-y-auto pb-2">
                <p className="text-body-sm text-muted-foreground">
                    Only you see this. {nanoName} gets it too, when it looks at the artifact for
                    you.
                </p>
                <ul className="mt-2 space-y-2">
                    {problems.map((problem) => (
                        <li key={`${problem.kind} ${problem.says}`}>
                            <p className="text-label text-muted-foreground">{headingOf(problem)}</p>
                            <p className="font-mono text-label wrap-anywhere">
                                {reveal(problem.says)}
                            </p>
                        </li>
                    ))}
                </ul>
            </div>
        </div>
    );
}
