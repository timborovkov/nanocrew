import { router } from '@inertiajs/react';
import { UsersIcon } from 'lucide-react';
import { useState } from 'react';

import ConfirmButton from '@/components/ConfirmButton';
import GuestLinks from '@/components/pages/GuestLinks';
import GuestRow from '@/components/pages/GuestRow';
import NewGuestLink from '@/components/pages/NewGuestLink';
import Problem from '@/components/Problem';
import { Button } from '@/components/ui/button';
import {
    Dialog,
    DialogContent,
    DialogDescription,
    DialogHeader,
    DialogTitle,
    DialogTrigger,
} from '@/components/ui/dialog';
import { labelOf, ROLES } from '@/lib/guests';
import type { Managed } from '@/lib/guests';
import { reveal } from '@/lib/reveal';
import { inBackground, orSay } from '@/lib/saves';

interface Props {
    page: number;
    isApp: boolean;
    /** What the nano that made it is called, if this guest may know. */
    nanoName: string;
    managed: Managed;
}

/** Who else has an artifact, for a guest who decides about the others. People in the space decide about such guests. */
export default function ManageGuests({ page, isApp, nanoName, managed }: Props) {
    const { guests, links, payer } = managed;
    const [error, setError] = useState<string>();
    const address = `/guest/${page}`;
    const options = {
        ...inBackground,
        ...orSay(setError),
        onStart: () => setError(undefined),
    };

    return (
        <Dialog>
            <DialogTrigger render={<Button variant="ghost" size="sm" />}>
                <UsersIcon /> Guests
            </DialogTrigger>
            <DialogContent>
                <DialogHeader>
                    <DialogTitle>Guests</DialogTitle>
                    <DialogDescription>
                        Everyone who joined with a link. The people who made this see them too.
                    </DialogDescription>
                </DialogHeader>
                <ul className="divide-y rounded-xl border bg-card">
                    {guests.map((guest) =>
                        guest.role === 'admin' ? (
                            <li key={guest.id} className="px-3 py-2">
                                <p className="truncate text-body">{reveal(guest.name)}</p>
                                <p className="text-body-sm text-muted-foreground">
                                    {labelOf(guest.role)}
                                    {guest.is_me && '. That’s you'}
                                </p>
                            </li>
                        ) : (
                            <GuestRow
                                key={guest.id}
                                guest={guest}
                                roles={ROLES}
                                isApp={isApp}
                                hasLink={links.some(({ id }) => id === guest.link_id)}
                                hasWritten={guest.role !== 'viewer'}
                                onRole={(role) =>
                                    router.patch(`${address}/guests/${guest.id}`, { role }, options)
                                }
                                onRemove={() =>
                                    router.delete(`${address}/guests/${guest.id}`, options)
                                }
                            />
                        ),
                    )}
                </ul>
                <GuestLinks
                    links={links}
                    onEnd={(id) => router.delete(`${address}/links/${id}`, options)}
                />
                <Problem text={error} />
                {payer ? (
                    <div className="space-y-3">
                        <p className="text-body-sm text-muted-foreground">
                            {payer} pays when those you invite write to {nanoName}, and can read
                            what they write. They see {payer}’s name and yours before they join.
                        </p>
                        <NewGuestLink
                            address={`${address}/links`}
                            only={['managed']}
                            isApp={isApp}
                            nanoName={nanoName}
                            open={links.map(({ id }) => id)}
                        />
                    </div>
                ) : (
                    <p className="text-body-sm text-muted-foreground">
                        Whoever invited you left, so you can’t invite others, nor let more of them
                        write to the nano.
                    </p>
                )}
                <div className="border-t pt-4">
                    <ConfirmButton
                        label="Delete this"
                        title="Delete this for everyone?"
                        action="Delete it"
                        size="sm"
                        onConfirm={() => router.delete(`${address}/artifact`, orSay(setError))}
                    >
                        It’s gone for all guests and for the people who made it, with all its
                        versions, comments and what it saved. Nobody can undo that.
                    </ConfirmButton>
                </div>
            </DialogContent>
        </Dialog>
    );
}
