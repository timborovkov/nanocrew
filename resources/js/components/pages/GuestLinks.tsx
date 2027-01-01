import { LinkIcon } from 'lucide-react';

import ShareRow from '@/components/pages/ShareRow';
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
            <ul aria-label="Links" className="space-y-2">
                {links.map((link) => (
                    <ShareRow
                        key={link.id}
                        sign={
                            <span className="flex size-8 shrink-0 items-center justify-center rounded-full bg-secondary text-muted-foreground">
                                <LinkIcon className="size-4" />
                            </span>
                        }
                        title={`Link from ${reveal(link.inviter)}${link.by_guest ? ', a guest' : ''}`}
                        note={`${labelOf(link.role)}. ${leftOf(link)}`}
                        actions={
                            <Button
                                variant="ghost"
                                size="sm"
                                className="text-muted-foreground"
                                aria-label={`End the link from ${shortTime(link.created_at)}`}
                                onClick={() => onEnd(link.id)}
                            >
                                End
                            </Button>
                        }
                    />
                ))}
            </ul>
        )
    );
}
