import { Link, router, useHttp, usePage } from '@inertiajs/react';
import { useState } from 'react';
import type { FormEvent } from 'react';

import Choice from '@/components/Choice';
import CopyLine from '@/components/CopyLine';
import Field from '@/components/Field';
import ReadGuest from '@/components/guests/ReadGuest';
import Problem from '@/components/Problem';
import { Button } from '@/components/ui/button';
import { DAYS, leftOf, limitsWith, meaningOf, ROLES, USES } from '@/lib/guests';
import type { FromOutside, Guest, GuestRole } from '@/lib/guests';
import { reveal } from '@/lib/reveal';
import { inBackground, NOT_SAVED, orSay } from '@/lib/saves';
import { shortTime } from '@/lib/time';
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
            {shared.links.length > 0 && (
                <ul className="divide-y rounded-xl border bg-card">
                    {shared.links.map((link) => (
                        <li key={link.id} className="flex items-center gap-2 px-3 py-2">
                            <div className="min-w-0 flex-1">
                                <p className="truncate text-body">
                                    Link from {link.inviter}, {shortTime(link.created_at)}
                                </p>
                                <p className="text-body-sm text-muted-foreground">
                                    {labelOf(link.role)}.{leftOf(link)}
                                </p>
                            </div>
                            <Button
                                variant="ghost"
                                size="sm"
                                aria-label={`End the link from ${shortTime(link.created_at)}`}
                                onClick={() => router.delete(`/guest-links/${link.id}`, options)}
                            >
                                End
                            </Button>
                        </li>
                    ))}
                </ul>
            )}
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
            <NewLink
                page={page}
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
    /** Whether the link they came by still works, which ends with them. */
    hasLink: boolean;
    onRole: (role: GuestRole) => void;
    onRemove: () => void;
    /** Pay for what they write from now on. */
    onPay: () => void;
}

function Row(props: RowProps) {
    const { guest, isApp, nanoName, hasLink, onRole, onRemove, onPay } = props;
    const { userId } = usePage<SharedProps>().props;
    // It asks right here, because a second dialog would cover who it's about...
    const [isAsking, setIsAsking] = useState(false);
    const [isReading, setIsReading] = useState(false);
    const isMine = guest.payer_id !== null && guest.payer_id === userId;
    const writes = guest.role !== 'viewer';
    const name = reveal(guest.name);

    if (isAsking) {
        return (
            <li className="space-y-2 px-3 py-2.5">
                <p className="text-body">
                    Remove {name}? They can’t open it from now on
                    {isApp && ', and what it saved only for them is deleted'}
                    {guest.has_written && ', with what they wrote'}.
                    {hasLink && ' The link they joined with ends too, for everyone.'}
                </p>
                <div className="flex gap-2">
                    <Button
                        ref={(button) => button?.focus()}
                        variant="outline"
                        size="sm"
                        onClick={() => setIsAsking(false)}
                    >
                        Cancel
                    </Button>
                    <Button variant="destructive" size="sm" onClick={onRemove}>
                        Remove
                    </Button>
                </div>
            </li>
        );
    }

    return (
        <li className="space-y-2 px-3 py-2">
            <div className="flex flex-wrap items-center gap-2">
                <div className="min-w-32 flex-1">
                    <p className="truncate text-body">{name}</p>
                    <p className="text-body-sm text-muted-foreground">
                        Last here {shortTime(guest.last_seen_at)}
                        {writes && guest.payer && `. ${isMine ? 'You pay' : `${guest.payer} pays`}`}
                    </p>
                </div>
                {isMine && guest.has_written && (
                    <Button
                        variant="ghost"
                        size="sm"
                        aria-expanded={isReading}
                        aria-label={`Messages from ${name}`}
                        onClick={() => setIsReading((isOpen) => !isOpen)}
                    >
                        Messages
                    </Button>
                )}
                <Choice
                    aria-label={`What ${name} may do`}
                    size="sm"
                    className="w-auto"
                    value={guest.role}
                    options={ROLES}
                    onChange={onRole}
                />
                <Button
                    variant="ghost"
                    size="sm"
                    aria-label={`Remove ${name}`}
                    onClick={() => setIsAsking(true)}
                >
                    Remove
                </Button>
            </div>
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
        </li>
    );
}

interface Terms {
    role: GuestRole;
    days: number;
    most_uses: number;
}

interface Made {
    id: number;
    link: string;
}

interface NewLinkProps {
    page: number;
    isApp: boolean;
    nanoName: string;
    /** The links that are still there. */
    open: number[];
}

/** A link only comes back from the request that makes it. */
function NewLink({ page, isApp, nanoName, open }: NewLinkProps) {
    const { data, setData, transform, post, processing, errors, response } = useHttp<Terms, Made>({
        role: 'viewer',
        days: 7,
        most_uses: 1,
    });
    const [failure, setFailure] = useState<string>();
    // Once the new one is in the list, it's gone from there when it's used up or ended...
    const [listed, setListed] = useState<number>();
    const isOpen = response && (response.id !== listed || open.includes(response.id));

    function make(event: FormEvent) {
        event.preventDefault();
        setFailure(undefined);
        transform(({ role, days, most_uses }) => ({
            role,
            days: days || null,
            most_uses: most_uses || null,
        }));
        post(`/pages/${page}/guest-links`, {
            onSuccess: ({ id }) => {
                router.reload({
                    only: ['page', 'artifact'],
                    onSuccess: () => setListed(id),
                });
            },
            onNetworkError: () => setFailure(NOT_SAVED),
            onHttpException: () => setFailure(NOT_SAVED),
        }).catch(() => undefined);
    }

    return (
        <form onSubmit={make} className="space-y-3">
            <div className="grid gap-3 sm:grid-cols-2">
                <div className="sm:col-span-2">
                    <Field label="They" hint={meaningOf(data.role, nanoName, isApp)}>
                        {(control) => (
                            <Choice
                                {...control}
                                value={data.role}
                                options={ROLES}
                                onChange={(role) => setData('role', role)}
                            />
                        )}
                    </Field>
                </div>
                <Field label="Who can join">
                    {(control) => (
                        <Choice
                            {...control}
                            value={data.most_uses}
                            options={USES}
                            onChange={(uses) => setData('most_uses', uses)}
                        />
                    )}
                </Field>
                <Field label="The link works">
                    {(control) => (
                        <Choice
                            {...control}
                            value={data.days}
                            options={DAYS}
                            onChange={(days) => setData('days', days)}
                        />
                    )}
                </Field>
            </div>
            <Button type="submit" variant="secondary" size="sm" disabled={processing}>
                Create link
            </Button>
            {isOpen && (
                <div className="space-y-1.5">
                    <CopyLine label="Link" text={response.link} />
                    <p role="status" className="text-body-sm text-warning">
                        Copy it now. You can’t see the link again.
                    </p>
                </div>
            )}
            <Problem text={failure ?? errors.role} />
        </form>
    );
}

function labelOf(role: GuestRole): string {
    return ROLES.find(({ value }) => value === role)?.label ?? '';
}
