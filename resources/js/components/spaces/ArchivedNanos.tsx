import { Link, usePage } from '@inertiajs/react';

import Face from '@/components/Face';
import { Button } from '@/components/ui/button';
import {
    Dialog,
    DialogContent,
    DialogDescription,
    DialogHeader,
    DialogTitle,
} from '@/components/ui/dialog';
import { restore } from '@/lib/archive';
import type { SharedProps } from '@/lib/types';

interface Props {
    open: boolean;
    onOpenChange: (open: boolean) => void;
}

/** The nanos of a space that were set aside, to read their chats or bring them back. */
export default function ArchivedNanos({ open, onOpenChange }: Props) {
    const { archived } = usePage<SharedProps>().props;

    return (
        <Dialog open={open} onOpenChange={onOpenChange}>
            <DialogContent>
                <DialogHeader>
                    <DialogTitle>Archived nanos</DialogTitle>
                    <DialogDescription>
                        {archived.length > 0
                            ? 'They keep everything they had, and do nothing until you restore them.'
                            : 'Nothing is archived any more.'}
                    </DialogDescription>
                </DialogHeader>
                {archived.length > 0 && (
                    <ul className="-mx-2">
                        {archived.map((nano) => (
                            <li key={nano.id} className="flex items-center gap-2 pr-2">
                                <Link
                                    href={`/nanos/${nano.id}`}
                                    onStart={() => onOpenChange(false)}
                                    className="flex min-h-14 min-w-0 flex-1 items-center gap-3 rounded-lg px-2 outline-none hover:bg-accent focus-visible:ring-2 focus-visible:ring-ring"
                                >
                                    <Face nano={nano} className="size-10" />
                                    <span className="truncate font-medium">{nano.name}</span>
                                </Link>
                                <Button
                                    variant="secondary"
                                    aria-label={`Restore ${nano.name}`}
                                    onClick={() => restore(nano)}
                                >
                                    Restore
                                </Button>
                            </li>
                        ))}
                    </ul>
                )}
            </DialogContent>
        </Dialog>
    );
}
