import { Head, Link, router, useForm, usePage } from '@inertiajs/react';
import { useState } from 'react';
import type { FormEvent } from 'react';

import ConfirmButton from '@/components/ConfirmButton';
import ServerAccess from '@/components/connections/ServerAccess';
import { SecretField } from '@/components/connections/SecretFields';
import SignInAgain from '@/components/connections/SignInAgain';
import Field from '@/components/Field';
import Problem from '@/components/Problem';
import Intro from '@/components/settings/Intro';
import Setting from '@/components/settings/Setting';
import SwitchField from '@/components/SwitchField';
import { Button } from '@/components/ui/button';
import { Input } from '@/components/ui/input';
import { Textarea } from '@/components/ui/textarea';
import { toolCount } from '@/lib/connections';
import { ifOffline, inBackground, inTurn, orSay } from '@/lib/saves';
import type { Server, SharedProps } from '@/lib/types';

const ADDRESS = '/settings/history';
const TIMELINE = 'https://thetimeline.cc';

interface Props {
    /** The connection it goes through. Null until someone connected a service. */
    server: Server | null;
    reports: boolean;
    about: string;
    /** Whether the sign-in lets nanos add something. */
    takesReports: boolean;
    redirectAddress: string;
}

export default function History({ server, reports, about, ...rest }: Props) {
    return (
        <>
            <Head title="Work history" />
            <Intro>
                Your nanos write down what they worked on, what was decided and why, and what’s
                still open. You, your team and your other nanos can look it up later. It’s off until
                you connect a place for it.
            </Intro>
            {server ? (
                <>
                    <Connected server={server} {...rest} />
                    <Reports key={about} reports={reports} about={about} />
                    <ServerAccess server={server} />
                </>
            ) : (
                <Connect />
            )}
        </>
    );
}

function TimelineLink() {
    return (
        <a
            className="text-link underline"
            href={TIMELINE}
            target="_blank"
            rel="noopener noreferrer"
        >
            thetimeline.cc
        </a>
    );
}

function Connect() {
    // Kept, because the page reads its props again soon after it opens, and this is gone then...
    const { flash } = usePage<SharedProps>();
    const [{ problem }] = useState(flash);
    const [offline, setOffline] = useState<string>();
    const [ownWay, setOwnWay] = useState(false);
    const { data, setData, transform, post, processing, errors } = useForm({
        service: 'timeline',
        address: '',
        secret: '',
    });
    const failed =
        offline ??
        (ownWay ? undefined : (errors.address ?? errors.secret)) ??
        (typeof problem === 'string' ? problem : undefined);

    function connect(event: FormEvent) {
        event.preventDefault();
        setOffline(undefined);
        transform((form) => ({
            ...form,
            address: (ownWay && form.address) || null,
            secret: (ownWay && form.secret) || null,
        }));
        post(ADDRESS, { preserveScroll: true, ...ifOffline(setOffline) });
    }

    return (
        <Setting
            id="service"
            title="The Timeline"
            about={
                <>
                    <p>
                        A shared memory for teams, by the people who make Nanocrew: <TimelineLink />
                        . It also takes in what happens in your other tools.
                    </p>
                    <p>It has a free plan, and you can run it on your own server.</p>
                </>
            }
        >
            <form onSubmit={connect} className="space-y-4">
                <div className="space-y-2 rounded-xl border px-4 py-3 text-body">
                    <p>
                        Once you connect it, your nanos send short reports there by themselves.
                        Everyone in your team on The Timeline can read them.
                    </p>
                    <p className="text-muted-foreground">
                        When you sign in, leave “Capture notes” on. Without it, nanos can only read.
                    </p>
                </div>
                {ownWay && (
                    <>
                        <Field
                            label="Address"
                            hint={`Leave it empty for ${TIMELINE.slice('https://'.length)}. For your own server, it ends in /api/mcp/server.`}
                            error={errors.address}
                        >
                            {(control) => (
                                <Input
                                    {...control}
                                    value={data.address}
                                    autoComplete="off"
                                    spellCheck={false}
                                    inputMode="url"
                                    maxLength={2000}
                                    onChange={(event) => setData('address', event.target.value)}
                                />
                            )}
                        </Field>
                        <SecretField
                            label="Key"
                            hint="From The Timeline, for when you can’t sign in from here. Leave it empty to sign in."
                            value={data.secret}
                            error={errors.secret}
                            required={false}
                            onChange={(secret) => setData('secret', secret)}
                        />
                    </>
                )}
                <div className="flex flex-wrap gap-2">
                    <Button type="submit" disabled={processing}>
                        Connect The Timeline
                    </Button>
                    {!ownWay && (
                        <Button type="button" variant="ghost" onClick={() => setOwnWay(true)}>
                            Use a key or my own server
                        </Button>
                    )}
                </div>
                <Problem text={failed} />
            </form>
        </Setting>
    );
}

interface ConnectedProps {
    server: Server;
    takesReports: boolean;
    redirectAddress: string;
}

function Connected({ server, takesReports, redirectAddress }: ConnectedProps) {
    const problem =
        server.problem ??
        (takesReports
            ? undefined
            : 'Your nanos can read it, but not add anything. Sign in again and leave “Capture notes” on.');

    return (
        <Setting
            id="service"
            title="The Timeline"
            about={
                <p>
                    {server.host === TIMELINE.slice('https://'.length) ? (
                        <>
                            Read what your nanos reported on <TimelineLink />.
                        </>
                    ) : (
                        'Read what your nanos reported on your own server.'
                    )}
                </p>
            }
            className="space-y-4"
        >
            <p
                role="status"
                className={`text-body wrap-anywhere ${problem ? 'text-destructive' : 'text-muted-foreground'}`}
            >
                {problem ?? `Connected to ${server.host}.`}
            </p>
            {server.to_review > 0 && (
                <p className="rounded-xl bg-muted px-4 py-3 text-body">
                    To look things up there, your nanos use its own tools.{' '}
                    {toolCount(server.to_review)} {server.to_review === 1 ? 'is' : 'are'} new or
                    changed.{' '}
                    <Link
                        className="text-link underline"
                        href={`/settings/connections/${server.id}`}
                    >
                        Read what they say about themselves
                    </Link>
                    , or your nanos ask before each use.
                </p>
            )}
            <div className="flex flex-wrap gap-2">
                <Button
                    variant="outline"
                    nativeButton={false}
                    render={<Link href={`/settings/connections/${server.id}`} />}
                >
                    Its tools
                </Button>
                {server.sign_in !== 'none' && (
                    <SignInAgain
                        server={server}
                        redirectAddress={redirectAddress}
                        registrar={null}
                        isAlone={false}
                    />
                )}
                <ConfirmButton
                    label="Disconnect"
                    title="Disconnect The Timeline?"
                    action="Disconnect"
                    onConfirm={() => router.delete(ADDRESS, { preserveScroll: true })}
                >
                    Your nanos stop reporting and can’t read it any more. What’s in it stays there.
                </ConfirmButton>
            </div>
        </Setting>
    );
}

function Reports({ reports, about }: { reports: boolean; about: string }) {
    const [error, setError] = useState<string>();
    const [offline, setOffline] = useState<string>();
    const { data, setData, patch, processing, errors, isDirty, recentlySuccessful } = useForm({
        about,
    });

    function turn(on: boolean) {
        setError(undefined);
        inTurn((done) =>
            router.patch(
                ADDRESS,
                { reports: on },
                {
                    ...inBackground,
                    ...orSay(setError),
                    optimistic: () => ({ reports: on }),
                    onFinish: done,
                },
            ),
        );
    }

    function save(event: FormEvent) {
        event.preventDefault();
        setOffline(undefined);
        patch(ADDRESS, { preserveScroll: true, ...ifOffline(setOffline) });
    }

    return (
        <Setting
            id="reports"
            title="Reports"
            about="Ten minutes after a chat went quiet, its nano reports what came of it, in a few sentences. If nothing did, it stays silent. You see each report in the chat."
            className="space-y-6"
        >
            <SwitchField
                label="Nanos report by themselves"
                hint="They don’t ask you each time. A report costs a request to their model or a few."
                error={error}
                checked={reports}
                onChange={turn}
            />
            <form onSubmit={save} className="space-y-3">
                <Field
                    label="What to report"
                    hint="What matters to you, and what to leave out. You can leave it empty."
                    error={errors.about ?? offline}
                >
                    {(control) => (
                        <Textarea
                            {...control}
                            value={data.about}
                            rows={3}
                            maxLength={1000}
                            placeholder="Only work for customers. Never mention prices."
                            onChange={(event) => setData('about', event.target.value)}
                        />
                    )}
                </Field>
                <div className="flex items-center gap-3">
                    <Button type="submit" disabled={processing || !isDirty}>
                        Save
                    </Button>
                    <p role="status" className="text-body-sm text-muted-foreground">
                        {recentlySuccessful && !isDirty ? 'Saved' : ''}
                    </p>
                </div>
            </form>
        </Setting>
    );
}
