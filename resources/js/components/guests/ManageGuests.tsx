import { router } from '@inertiajs/react';
import { UsersIcon } from 'lucide-react';
import { useState } from 'react';

import ConfirmButton from '@/components/ConfirmButton';
import Initial from '@/components/Initial';
import GuestLinks from '@/components/pages/GuestLinks';
import GuestRow, { GUEST_SIGN } from '@/components/pages/GuestRow';
import NewGuestLink from '@/components/pages/NewGuestLink';
import ShareRow from '@/components/pages/ShareRow';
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
            <DialogContent className="gap-5 sm:max-w-md sm:p-5">
                <DialogHeader className="gap-1">
                    <DialogTitle>Guests</DialogTitle>
                    <DialogDescription>
                        Invite people, and decide what they may do.
                    </DialogDescription>
                </DialogHeader>
                {payer ? (
                    <div className="space-y-3">
                        <NewGuestLink
                            address={`${address}/links`}
                            only={['managed']}
                            isApp={isApp}
                            nanoName={nanoName}
                            open={links.map(({ id }) => id)}
                        />
                        <p className="text-body-sm text-muted-foreground">
                            They see {payer}’s name and yours before they join. {payer} pays when
                            they write to {nanoName}, and can read that.
                        </p>
                    </div>
                ) : (
                    <p className="text-body-sm text-muted-foreground">
                        Whoever invited you left, so you can’t invite others, nor let more of them
                        write to the nano.
                    </p>
                )}
                <div className="space-y-2">
                    <ul aria-label="Guests" className="space-y-2">
                        {guests.map((guest) =>
                            guest.role === 'admin' ? (
                                <ShareRow
                                    key={guest.id}
                                    sign={
                                        <Initial name={reveal(guest.name)} className={GUEST_SIGN} />
                                    }
                                    title={reveal(guest.name)}
                                    note={`${labelOf(guest.role)}${guest.is_me ? '. That’s you' : ''}`}
                                />
                            ) : (
                                <GuestRow
                                    key={guest.id}
                                    guest={guest}
                                    roles={ROLES}
                                    isApp={isApp}
                                    hasLink={links.some(({ id }) => id === guest.link_id)}
                                    hasWritten={guest.role !== 'viewer'}
                                    onRole={(role) =>
                                        router.patch(
                                            `${address}/guests/${guest.id}`,
                                            { role },
                                            options,
                                        )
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
                </div>
                <Problem text={error} />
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
