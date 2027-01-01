import { Button } from '@/components/ui/button';
import { labelOf, leftOf } from '@/lib/guests';
import type { GuestLink } from '@/lib/guests';
import { reveal } from '@/lib/reveal';
import { shortTime } from '@/lib/time';

interface Props {
    links: GuestLink[];
    onEnd: (id: number) => void;
}

/** The links that still let someone in. */
export default function GuestLinks({ links, onEnd }: Props) {
    return (
        links.length > 0 && (
            <ul aria-label="Links" className="divide-y rounded-xl border bg-card">
                {links.map((link) => (
                    <li key={link.id} className="flex items-center gap-2 px-3 py-2">
                        <div className="min-w-0 flex-1">
                            <p className="truncate text-body">
                                Link from {reveal(link.inviter)}
                                {link.by_guest && ', a guest'}, {shortTime(link.created_at)}
                            </p>
                            <p className="text-body-sm text-muted-foreground">
                                {labelOf(link.role)}. {leftOf(link)}
                            </p>
                        </div>
                        <Button
                            variant="ghost"
                            size="sm"
                            aria-label={`End the link from ${shortTime(link.created_at)}`}
                            onClick={() => onEnd(link.id)}
                        >
                            End
                        </Button>
                    </li>
                ))}
            </ul>
        )
    );
}
