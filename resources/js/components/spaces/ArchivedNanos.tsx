import { Link, usePage } from '@inertiajs/react';
import { SearchIcon } from 'lucide-react';
import { useRef, useState } from 'react';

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
import { useTouch } from '@/lib/touch';
import type { SharedProps } from '@/lib/types';
import { cn } from '@/lib/utils';

interface Props {
    open: boolean;
    onOpenChange: (open: boolean) => void;
}

/** The nanos of a space that were set aside, to read their chats or bring them back. */
export default function ArchivedNanos({ open, onOpenChange }: Props) {
    const { archived } = usePage<SharedProps>().props;
    const popup = useRef<HTMLDivElement>(null);
    const isTouch = useTouch();
    const isLong = hasMany({ crew: [], groups: [], archived });

    return (
        <Dialog open={open} onOpenChange={onOpenChange}>
            <DialogContent
                ref={popup}
                // In the search, a phone's keyboard would cover the list at once...
                initialFocus={isTouch ? popup : undefined}
                className={cn(
                    'flex flex-col overflow-hidden',
                    // As high with every search, so nothing jumps while someone types...
                    isLong && 'h-144',
                )}
            >
                <DialogHeader>
                    <DialogTitle>Archived nanos</DialogTitle>
                    <DialogDescription>
                        {archived.length > 0
                            ? 'They keep everything they had, and do nothing until you restore them.'
                            : 'Nothing is archived any more.'}
                    </DialogDescription>
                </DialogHeader>
                {archived.length > 0 && (
                    <Rows isLong={isLong} onLeave={() => onOpenChange(false)} />
                )}
            </DialogContent>
        </Dialog>
    );
}

/** Only this part scrolls. What's searched for is gone once it closes. */
function Rows({ isLong, onLeave }: { isLong: boolean; onLeave: () => void }) {
    const { archived } = usePage<SharedProps>().props;
    const [query, setQuery] = useState('');
    const [problem, setProblem] = useState<string>();
    const found = listCrew({ crew: [], groups: [], archived }, isLong ? query : '').archived;

    return (
        <>
            {isLong && (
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
                    />
                </div>
            )}
            {problem && <Problem text={problem} />}
            {found.length === 0 && (
                <p role="status" className="text-muted-foreground">
                    Nothing matches.
                </p>
            )}
            <ul className="-mx-2 -mb-4 min-h-0 overflow-y-auto overscroll-contain pb-4">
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
                            onClick={() => {
                                setProblem(undefined);
                                restore(nano, setProblem);
                            }}
                        >
                            Restore
                        </Button>
                    </li>
                ))}
            </ul>
        </>
    );
}
