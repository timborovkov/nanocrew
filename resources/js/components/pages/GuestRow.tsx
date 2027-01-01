import { useState } from 'react';
import type { ReactNode } from 'react';

import Choice from '@/components/Choice';
import { Button } from '@/components/ui/button';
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
    /** More that can be done with them. */
    action?: ReactNode;
    children?: ReactNode;
    onRole: (role: GuestRole) => void;
    onRemove: () => void;
}

/** Someone from outside who has an artifact, for whoever decides about them. */
export default function GuestRow(props: Props) {
    const { guest, roles, isApp, hasLink, hasWritten, note, action, children } = props;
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
        <li className="space-y-2 px-3 py-2">
            <div className="flex flex-wrap items-center gap-2">
                <div className="min-w-32 flex-1">
                    <p className="truncate text-body">{name}</p>
                    <p className="text-body-sm break-words text-muted-foreground">
                        Last here {shortTime(guest.last_seen_at)}
                        {note && `. ${note}`}
                    </p>
                </div>
                {action}
                <Choice
                    aria-label={`What ${name} may do`}
                    size="sm"
                    className="w-auto"
                    value={guest.role}
                    options={roles}
                    onChange={(role) =>
                        role === 'admin' && guest.role !== 'admin'
                            ? setAsking('admin')
                            : onRole(role)
                    }
                />
                <Button
                    variant="ghost"
                    size="sm"
                    aria-label={`Remove ${name}`}
                    onClick={() => setAsking('remove')}
                >
                    Remove
                </Button>
            </div>
            {children}
        </li>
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
        <li className="space-y-2 px-3 py-2.5">
            <p className="text-body break-words">{children}</p>
            <div className="flex gap-2">
                <Button
                    ref={(button) => button?.focus()}
                    variant="outline"
                    size="sm"
                    onClick={onCancel}
                >
                    Cancel
                </Button>
                <Button
                    variant={isDestructive ? 'destructive' : 'default'}
                    size="sm"
                    onClick={onConfirm}
                >
                    {action}
                </Button>
            </div>
        </li>
    );
}
