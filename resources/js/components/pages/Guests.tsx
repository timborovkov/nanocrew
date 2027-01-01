import { Link, router, usePage } from '@inertiajs/react';
import { MessageCircleIcon } from 'lucide-react';
import { useId, useState } from 'react';

import Choice from '@/components/Choice';
import ReadGuest from '@/components/guests/ReadGuest';
import GuestLinks from '@/components/pages/GuestLinks';
import GuestRow from '@/components/pages/GuestRow';
import NewGuestLink from '@/components/pages/NewGuestLink';
import Problem from '@/components/Problem';
import { Button } from '@/components/ui/button';
import { DropdownMenuItem } from '@/components/ui/dropdown-menu';
import { Label } from '@/components/ui/label';
import { ALL_ROLES, limitsWith } from '@/lib/guests';
import type { FromOutside, Guest, GuestRole } from '@/lib/guests';
import { reveal } from '@/lib/reveal';
import { inBackground, orSay } from '@/lib/saves';
import type { SharedProps } from '@/lib/types';

interface Props {
    page: number;
    nanoName: string;
    /** Whether there's something to use, and not only to read. */
    isApp: boolean;
    shared: FromOutside;
}

/** People without an account who have this one artifact, and the links that let them in. */
export default function Guests({ page, nanoName, isApp, shared }: Props) {
    const [error, setError] = useState<string>();
    const [next, setNext] = useState<GuestRole>('viewer');
    // What it costs only matters once someone can write...
    const someoneWrites = [
        next,
        ...[...shared.guests, ...shared.links].map(({ role }) => role),
    ].some((role) => role !== 'viewer');
    const options = {
        ...inBackground,
        ...orSay(setError),
        onStart: () => setError(undefined),
    };

    return (
        <section aria-label="Guests" className="grid grid-cols-1 gap-5">
            <div className="space-y-2">
                <h3 className="text-body font-medium">Invite a guest</h3>
                <NewGuestLink
                    address={`/pages/${page}/guest-links`}
                    only={['page', 'artifact']}
                    isApp={isApp}
                    nanoName={nanoName}
                    open={shared.links.map(({ id }) => id)}
                    onRole={setNext}
                />
            </div>
            <div className="space-y-2 empty:hidden">
                {shared.guests.length > 0 && (
                    <ul aria-label="Guests" className="space-y-2">
                        {shared.guests.map((guest) => (
                            <Row
                                key={guest.id}
                                guest={guest}
                                isApp={isApp}
                                nanoName={nanoName}
                                hasLink={shared.links.some(({ id }) => id === guest.link_id)}
                                onRole={(role) =>
                                    router.patch(`/guests/${guest.id}`, { role }, options)
                                }
                                onRemove={() => router.delete(`/guests/${guest.id}`, options)}
                                onPay={() => router.post(`/guests/${guest.id}/chat`, {}, options)}
                            />
                        ))}
                    </ul>
                )}
                <GuestLinks
                    links={shared.links}
                    onEnd={(id) => router.delete(`/guest-links/${id}`, options)}
                />
            </div>
            <Problem text={error} />
            {someoneWrites && (
                <Messages
                    nanoName={nanoName}
                    shared={shared}
                    onChange={(messages_a_day) =>
                        router.put(`/pages/${page}/guest-limit`, { messages_a_day }, options)
                    }
                />
            )}
        </section>
    );
}

interface MessagesProps {
    nanoName: string;
    shared: FromOutside;
    onChange: (limit: number) => void;
}

/** How much guests may write to the nano, and what that means for whoever invites them. */
function Messages({ nanoName, shared, onChange }: MessagesProps) {
    const id = useId();
    const { messages_a_day: limit, costs } = shared;

    return (
        <div className="space-y-1">
            <div className="flex items-center justify-between gap-4">
                <Label htmlFor={id}>Messages to {nanoName}</Label>
                <Choice
                    id={id}
                    aria-describedby={`${id}-note`}
                    size="sm"
                    isQuiet
                    className="-me-1.5"
                    value={limit}
                    options={limitsWith(limit)}
                    onChange={onChange}
                />
            </div>
            <div id={`${id}-note`} className="space-y-1 text-body-sm text-muted-foreground">
                <p>
                    {limit > 0
                        ? 'For each guest. You pay for those you invite, and only you and they read what’s said.'
                        : `Guests can’t write to ${nanoName}.`}
                </p>
                {limit > 0 && !costs.can_answer && (
                    <p className="text-warning">
                        Yours can’t write yet: you have no model that may answer them. Pick one with
                        an API key, or as your backup, in{' '}
                        <Link href="/settings/models" className="underline">
                            Settings
                        </Link>
                        . OpenAI doesn’t let a ChatGPT plan answer other people.
                    </p>
                )}
                {limit > 0 && costs.can_answer && costs.has_no_limit && (
                    <p className="text-warning">
                        You have no limit on your spending.{' '}
                        <Link href="/settings/usage" className="underline">
                            Set one
                        </Link>{' '}
                        first.
                    </p>
                )}
            </div>
        </div>
    );
}

interface RowProps {
    guest: Guest;
    isApp: boolean;
    nanoName: string;
    hasLink: boolean;
    onRole: (role: GuestRole) => void;
    onRemove: () => void;
    /** Pay for what they write from now on. */
    onPay: () => void;
}

function Row({ guest, isApp, nanoName, hasLink, onRole, onRemove, onPay }: RowProps) {
    const { userId } = usePage<SharedProps>().props;
    const [isReading, setIsReading] = useState(false);
    const isMine = guest.payer_id !== null && guest.payer_id === userId;
    const writes = guest.role !== 'viewer';
    const notes = [
        guest.let_in_by && `Invited by ${reveal(guest.let_in_by)}`,
        writes && guest.payer && (isMine ? 'You pay' : `${guest.payer} pays`),
    ];

    return (
        <GuestRow
            guest={guest}
            roles={ALL_ROLES}
            isApp={isApp}
            hasLink={hasLink}
            hasWritten={guest.has_written}
            note={notes.filter(Boolean).join('. ')}
            menu={
                isMine &&
                guest.has_written && (
                    <DropdownMenuItem onClick={() => setIsReading((isOpen) => !isOpen)}>
                        <MessageCircleIcon /> {isReading ? 'Hide messages' : 'Read messages'}
                    </DropdownMenuItem>
                )
            }
            onRole={onRole}
            onRemove={onRemove}
        >
            {writes && guest.payer_id === null && (
                <div className="flex flex-wrap items-center gap-2 text-body-sm text-muted-foreground">
                    <p className="min-w-40 flex-1">
                        Whoever invited them left, so they can’t write to {nanoName}.
                    </p>
                    <Button variant="secondary" size="sm" onClick={onPay}>
                        Pay for them
                    </Button>
                </div>
            )}
            {isReading && <ReadGuest guest={guest} nanoName={nanoName} />}
        </GuestRow>
    );
}
