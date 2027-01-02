import { EllipsisIcon, UserMinusIcon } from 'lucide-react';
import { useState } from 'react';
import type { ReactNode } from 'react';

import Choice from '@/components/Choice';
import Initial from '@/components/Initial';
import ShareRow from '@/components/pages/ShareRow';
import { Button } from '@/components/ui/button';
import {
    DropdownMenu,
    DropdownMenuContent,
    DropdownMenuItem,
    DropdownMenuTrigger,
} from '@/components/ui/dropdown-menu';
import type { GuestCard, GuestRole, ROLES } from '@/lib/guests';
import { reveal } from '@/lib/reveal';
import { shortTime } from '@/lib/time';

interface Props {
    guest: GuestCard;
    /** What they can be made. */
    roles: typeof ROLES;
    isApp: boolean;
    /** Whether the link they came by still works, which ends with them. */
    hasLink: boolean;
    /** Whether something they wrote to the nano goes with them. */
    hasWritten: boolean;
    /** What else there is to say under their name. */
    note?: string;
    /** More that can be done with them, as items of a menu. */
    menu?: ReactNode;
    children?: ReactNode;
    onRole: (role: GuestRole) => void;
    onRemove: () => void;
}

/** How the letter of a guest looks. */
export const GUEST_SIGN = 'size-8 bg-secondary text-body-sm text-secondary-foreground';

/** Someone from outside who has an artifact, for whoever decides about them. */
export default function GuestRow(props: Props) {
    const { guest, roles, isApp, hasLink, hasWritten, note, menu, children } = props;
    const { onRole, onRemove } = props;
    // It asks right here, because a second dialog would cover who it's about...
    const [asking, setAsking] = useState<'remove' | 'admin'>();
    const name = reveal(guest.name);

    if (asking === 'admin') {
        return (
            <Ask
                action="Let them manage it"
                onCancel={() => setAsking(undefined)}
                onConfirm={() => {
                    setAsking(undefined);
                    onRole('admin');
                }}
            >
                Let {name} manage this? They can invite others, and you pay when those write to the
                nano. They also decide what guests may do, and can delete this for everyone.
            </Ask>
        );
    }

    if (asking === 'remove') {
        return (
            <Ask
                action="Remove"
                isDestructive
                onCancel={() => setAsking(undefined)}
                onConfirm={onRemove}
            >
                Remove {name}? They can’t open it from now on
                {isApp && ', and what it saved only for them is deleted'}
                {hasWritten && ', with what they wrote to the nano'}.
                {hasLink && ' The link they joined with ends too, for everyone.'}
            </Ask>
        );
    }

    return (
        <ShareRow
            sign={<Initial name={name} className={GUEST_SIGN} />}
            title={name}
            note={[note, `Seen ${shortTime(guest.last_seen_at)}`.replace(/\s/g, '\u00A0')]
                .filter(Boolean)
                .join('. ')}
            actions={
                <>
                    <Choice
                        aria-label={`What ${name} may do`}
                        size="sm"
                        isQuiet
                        value={guest.role}
                        options={roles}
                        onChange={(role) =>
                            role === 'admin' && guest.role !== 'admin'
                                ? setAsking('admin')
                                : onRole(role)
                        }
                    />
                    <DropdownMenu>
                        <DropdownMenuTrigger
                            render={
                                <Button
                                    variant="ghost"
                                    size="icon-sm"
                                    aria-label={`More for ${name}`}
                                    className="text-muted-foreground"
                                />
                            }
                        >
                            <EllipsisIcon />
                        </DropdownMenuTrigger>
                        <DropdownMenuContent align="end" className="w-48">
                            {menu}
                            <DropdownMenuItem
                                variant="destructive"
                                onClick={() => setAsking('remove')}
                            >
                                <UserMinusIcon /> Remove
                            </DropdownMenuItem>
                        </DropdownMenuContent>
                    </DropdownMenu>
                </>
            }
        >
            {children}
        </ShareRow>
    );
}

interface AskProps {
    action: string;
    isDestructive?: boolean;
    children: ReactNode;
    onCancel: () => void;
    onConfirm: () => void;
}

function Ask({ action, isDestructive = false, children, onCancel, onConfirm }: AskProps) {
    return (
        <li className="space-y-3 rounded-xl bg-muted p-3">
            <p className="text-body break-words">{children}</p>
            <div className="flex gap-2">
                <Button
                    ref={(button) => button?.focus()}
                    variant="ghost"
                    size="sm"
                    onClick={onCancel}
                >
                    Cancel
                </Button>
                <Button
                    variant={isDestructive ? 'destructive' : 'outline'}
                    size="sm"
                    onClick={onConfirm}
                >
                    {action}
                </Button>
            </div>
        </li>
    );
}
