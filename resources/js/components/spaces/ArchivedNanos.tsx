import { Link, router, usePage } from '@inertiajs/react';
import { SearchIcon } from 'lucide-react';
import { useEffect, useRef, useState } from 'react';
import type { KeyboardEvent } from 'react';

import Face from '@/components/Face';
import Problem from '@/components/Problem';
import { Button } from '@/components/ui/button';
import {
    Dialog,
    DialogContent,
    DialogDescription,
    DialogHeader,
    DialogTitle,
} from '@/components/ui/dialog';
import { Input } from '@/components/ui/input';
import { restore } from '@/lib/archive';
import { hasMany, listCrew } from '@/lib/crew';
import { say } from '@/lib/toasts';
import { useTouch } from '@/lib/touch';
import type { Archived, SharedProps } from '@/lib/types';
import { cn } from '@/lib/utils';

interface Props {
    open: boolean;
    onOpenChange: (open: boolean) => void;
}

/** The nanos of a space that were set aside, to read their chats or bring them back. */
export default function ArchivedNanos({ open, onOpenChange }: Props) {
    const popup = useRef<HTMLDivElement>(null);
    const isTouch = useTouch();
    const [problem, setProblem] = useState<string>();
    const isOpen = useRef(false);

    useEffect(() => {
        isOpen.current = open;

        return () => {
            isOpen.current = false;
        };
    }, [open]);

    function change(opens: boolean) {
        setProblem(undefined);
        onOpenChange(opens);
    }

    /** The dialog would cover the line at the bottom, and they may have closed it, or opened it again. */
    function tell(reason?: string) {
        if (reason && !isOpen.current) {
            say({ text: reason, isProblem: true });
        } else {
            setProblem(reason);
        }
    }

    return (
        <Dialog open={open} onOpenChange={change}>
            <DialogContent
                ref={popup}
                // In the search, a phone's keyboard would cover the list at once...
                initialFocus={isTouch ? popup : undefined}
                className="flex flex-col"
            >
                <Shelf problem={problem} onProblem={tell} onLeave={() => change(false)} />
            </DialogContent>
        </Dialog>
    );
}

/** What's in the dialog. All it remembers is gone once that closes. */
function Shelf({
    problem,
    onProblem,
    onLeave,
}: {
    problem?: string;
    onProblem: (reason?: string) => void;
    onLeave: () => void;
}) {
    const { archived } = usePage<SharedProps>().props;
    // It stays as it opened, or the search would go away while someone restores what it found...
    const [isLong] = useState(() => hasMany({ crew: [], groups: [], pages: [], archived }));
    const [query, setQuery] = useState('');
    /** The ones on their way back, before the server says so. */
    const [leaving, setLeaving] = useState<ReadonlySet<number>>(new Set());
    const left = archived.filter(({ id }) => !leaving.has(id));
    const found = listCrew({ crew: [], groups: [], pages: [], archived: left }, query).archived;

    function bringBack({ id }: Archived) {
        onProblem(undefined);
        setLeaving((all) => new Set([...all, id]));
        restore({ id }, (reason) => {
            onProblem(reason);
            setLeaving((all) => new Set([...all].filter((other) => other !== id)));
        });
    }

    function press(event: KeyboardEvent) {
        const [first] = found;

        // Enter also ends a word in Japanese or Chinese...
        if (event.key === 'Enter' && !event.nativeEvent.isComposing && query.trim() && first) {
            router.visit(`/nanos/${first.id}`, { onStart: onLeave });
        }
    }

    return (
        // As high with every search, so nothing jumps while someone types...
        <div className={cn('flex min-h-0 flex-col gap-4', isLong && 'h-136')}>
            <DialogHeader>
                <DialogTitle>Archived nanos</DialogTitle>
                <DialogDescription>
                    {left.length > 0
                        ? 'They keep everything they had, and do nothing until you restore them.'
                        : 'Nothing is archived any more.'}
                </DialogDescription>
            </DialogHeader>
            {isLong && left.length > 0 && (
                <div className="relative shrink-0">
                    <SearchIcon
                        aria-hidden="true"
                        className="pointer-events-none absolute top-1/2 left-3 size-4 -translate-y-1/2 text-muted-foreground"
                    />
                    <Input
                        type="search"
                        aria-label="Search archived nanos"
                        placeholder="Search"
                        autoComplete="off"
                        className="pl-9"
                        value={query}
                        onChange={(event) => setQuery(event.target.value)}
                        onKeyDown={press}
                    />
                </div>
            )}
            {problem && <Problem text={problem} />}
            {left.length > 0 && found.length === 0 && (
                <p role="status" className="text-muted-foreground">
                    Nothing matches.
                </p>
            )}
            {found.length > 0 && (
                <ul
                    className={cn(
                        '-mx-2 -mb-4 min-h-0 overflow-y-auto overscroll-contain pb-4',
                        // On a very low screen the whole dialog scrolls instead...
                        isLong && 'min-h-36',
                    )}
                >
                    {found.map((nano) => (
                        <li key={nano.id} className="flex items-center gap-2 pr-2">
                            <Link
                                href={`/nanos/${nano.id}`}
                                onStart={onLeave}
                                className="flex min-h-14 min-w-0 flex-1 items-center gap-3 rounded-lg px-2 outline-none hover:bg-accent focus-visible:ring-2 focus-visible:ring-ring focus-visible:ring-inset"
                            >
                                <Face nano={nano} className="size-10" />
                                <span className="truncate font-medium">{nano.name}</span>
                            </Link>
                            <Button
                                variant="secondary"
                                aria-label={`Restore ${nano.name}`}
                                onClick={() => bringBack(nano)}
                            >
                                Restore
                            </Button>
                        </li>
                    ))}
                </ul>
            )}
        </div>
    );
}
