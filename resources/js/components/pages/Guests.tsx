import { Link, router, usePage } from '@inertiajs/react';
import { useState } from 'react';

import Choice from '@/components/Choice';
import Field from '@/components/Field';
import ReadGuest from '@/components/guests/ReadGuest';
import GuestLinks from '@/components/pages/GuestLinks';
import GuestRow from '@/components/pages/GuestRow';
import NewGuestLink from '@/components/pages/NewGuestLink';
import Problem from '@/components/Problem';
import { Button } from '@/components/ui/button';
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
    const mayWrite = shared.messages_a_day > 0;
    const options = {
        ...inBackground,
        ...orSay(setError),
        onStart: () => setError(undefined),
    };

    return (
        <section aria-label="Guests" className="space-y-4">
            <div className="space-y-1">
                <h3 className="text-body font-medium">Guests</h3>
                <p className="text-body-sm text-muted-foreground">
                    Invite people with a link. They join with just a name, and see only this
                    {isApp && ', with everything it saved for everyone'}. Whatever {nanoName}{' '}
                    changes shows up for them at once.
                </p>
            </div>
            {shared.guests.length > 0 && (
                <ul className="divide-y rounded-xl border bg-card">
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
            <Problem text={error} />
            <Field
                label={`Messages to ${nanoName} a day, for each guest`}
                hint={
                    mayWrite
                        ? `${nanoName} answers them with your model and at your cost, for those you invited. It gets nothing there but this, and only you and the guest read what’s said.`
                        : `Guests can’t write to ${nanoName}.`
                }
            >
                {(control) => (
                    <Choice
                        {...control}
                        value={shared.messages_a_day}
                        options={limitsWith(shared.messages_a_day)}
                        onChange={(messages_a_day) =>
                            router.put(`/pages/${page}/guest-limit`, { messages_a_day }, options)
                        }
                    />
                )}
            </Field>
            {mayWrite && !shared.costs.can_answer && (
                <p className="text-body-sm text-warning">
                    Guests you invite can’t write to {nanoName}, because you have no model that may
                    answer them. Choose one with an API key for it, or as your backup, in{' '}
                    <Link href="/settings/models" className="underline">
                        Settings
                    </Link>
                    . OpenAI doesn’t let a ChatGPT plan answer other people.
                </p>
            )}
            {mayWrite && shared.costs.can_answer && shared.costs.has_no_limit && (
                <p className="text-body-sm text-warning">
                    You have no limit on what you spend in a month.{' '}
                    <Link href="/settings/usage" className="underline">
                        Set one
                    </Link>{' '}
                    before you let people write at your cost.
                </p>
            )}
            <NewGuestLink
                address={`/pages/${page}/guest-links`}
                only={['page', 'artifact']}
                isApp={isApp}
                nanoName={nanoName}
                open={shared.links.map(({ id }) => id)}
            />
        </section>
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
            action={
                isMine &&
                guest.has_written && (
                    <Button
                        variant="ghost"
                        size="sm"
                        aria-expanded={isReading}
                        aria-label={`Messages from ${reveal(guest.name)}`}
                        onClick={() => setIsReading((isOpen) => !isOpen)}
                    >
                        Messages
                    </Button>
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
