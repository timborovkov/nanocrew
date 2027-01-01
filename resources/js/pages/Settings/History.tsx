import { Head, Link, router, useForm, usePage } from '@inertiajs/react';
import { ExternalLinkIcon } from 'lucide-react';
import { useState } from 'react';
import type { FormEvent } from 'react';

import ConfirmButton from '@/components/ConfirmButton';
import AppLogo from '@/components/connections/AppLogo';
import ServerAccess from '@/components/connections/ServerAccess';
import { SecretField } from '@/components/connections/SecretFields';
import SignInAgain from '@/components/connections/SignInAgain';
import Field from '@/components/Field';
import Problem from '@/components/Problem';
import Intro from '@/components/settings/Intro';
import Setting from '@/components/settings/Setting';
import SwitchField from '@/components/SwitchField';
import { Button } from '@/components/ui/button';
import { buttonVariants } from '@/components/ui/button-variants';
import { Input } from '@/components/ui/input';
import { Textarea } from '@/components/ui/textarea';
import { toolCount } from '@/lib/connections';
import { ifOffline, inBackground, inTurn, orSay } from '@/lib/saves';
import type { Server, SharedProps } from '@/lib/types';
import { cn } from '@/lib/utils';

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
                still open. You, your team and your other nanos can look it up later.
                {!server && ' It’s off until you connect a place for it.'}
            </Intro>
            {server ? (
                <>
                    <Connected server={server} {...rest} />
                    <Reports key={about} reports={reports} about={about} />
                    <ServerAccess
                        server={server}
                        title="Which nanos"
                        about="Only these report, and only these can look things up there. They do it for you and nobody else."
                    />
                    <LookingUp server={server} />
                </>
            ) : (
                <Connect />
            )}
        </>
    );
}

/** The name of the service, with its logo. */
function Title() {
    return (
        <span className="mb-2 flex items-center gap-2.5">
            <AppLogo app="the-timeline" name="The Timeline" className="size-7" />
            The Timeline
        </span>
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
            title={<Title />}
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
                <Example />
                <p className="text-body">
                    Your nanos send reports like this by themselves, without asking each time.
                    Everyone in your team on The Timeline can read them.
                </p>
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
                <div className="flex flex-wrap gap-2 max-sm:flex-col max-sm:items-stretch">
                    <Button type="submit" disabled={processing}>
                        Connect The Timeline
                    </Button>
                    {!ownWay && (
                        <Button type="button" variant="ghost" onClick={() => setOwnWay(true)}>
                            Use a key or my own server
                        </Button>
                    )}
                </div>
                {!ownWay && (
                    <p className="text-body-sm text-muted-foreground">
                        When you sign in, leave “Capture notes” on. Without it, nanos can only read.
                    </p>
                )}
                <Problem text={failed} />
            </form>
        </Setting>
    );
}

function Example() {
    return (
        <figure className="space-y-2">
            <figcaption className="text-body-sm text-muted-foreground">
                What a report looks like
            </figcaption>
            <div className="space-y-1 rounded-xl bg-card p-4 text-body">
                <p className="font-medium">The shop takes payments through Mollie</p>
                <p>
                    We chose Mollie over Stripe, because it costs less for iDEAL, which most
                    customers use. Test payments work. Still open: Ada has to confirm the bank
                    account before it goes live.
                </p>
                <p className="text-body-sm text-muted-foreground">Reported by Pip</p>
            </div>
        </figure>
    );
}

interface ConnectedProps {
    server: Server;
    takesReports: boolean;
    redirectAddress: string;
}

function Connected({ server, takesReports, redirectAddress }: ConnectedProps) {
    const again = useForm<{ check?: string }>({});
    const problem =
        again.errors.check ??
        server.problem ??
        (takesReports
            ? undefined
            : 'Your nanos can read it, but not add anything. Sign in again and leave “Capture notes” on.');

    return (
        <Setting
            id="service"
            title={<Title />}
            about="Where the reports go. Your team reads them there."
            className="space-y-4"
        >
            <p
                role="status"
                className={`text-body wrap-anywhere ${problem ? 'text-destructive' : 'text-muted-foreground'}`}
            >
                {problem ?? `Connected to ${server.host}.`}
            </p>
            <div className="flex flex-wrap gap-2">
                {server.problem && !server.needs_sign_in && (
                    <Button
                        variant="outline"
                        disabled={again.processing}
                        onClick={() =>
                            again.post(`/settings/connections/${server.id}/check`, {
                                preserveScroll: true,
                            })
                        }
                    >
                        Try again
                    </Button>
                )}
                <a
                    className={cn(buttonVariants({ variant: 'outline' }))}
                    href={new URL(server.address).origin}
                    target="_blank"
                    rel="noopener noreferrer"
                >
                    Open The Timeline
                    <ExternalLinkIcon />
                </a>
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

/** Reading there, which goes by the rules for any connected tools. */
function LookingUp({ server }: { server: Server }) {
    const count = server.to_review;

    return (
        <Setting
            id="looking-up"
            title="Looking things up"
            about="Before they go on with earlier work, nanos can read there what was done and why."
            className="space-y-4"
        >
            <p className="text-body">
                {count > 0
                    ? 'Nanos ask you before each look, until you’ve reviewed its tools.'
                    : 'You’ve read what its tools say about themselves. Nanos use them by your approval settings.'}
            </p>
            <Button
                variant="outline"
                nativeButton={false}
                render={<Link href={`${ADDRESS}/tools`} />}
            >
                {count > 0 ? `Review ${toolCount(count)}` : 'See its tools'}
            </Button>
            {server.sign_in === 'oauth' && <Asking server={server} />}
        </Setting>
    );
}

/** A sign-in of its own, because plain members of a team can't get through one that asks for this. */
function Asking({ server }: { server: Server }) {
    const { post, processing, errors } = useForm({ address: '', secret: '', may_ask: true });

    return (
        <div className="space-y-3">
            <p className="text-body">
                Nanos can also put a question to The Timeline’s own agent. That uses your plan
                there, and only an owner or admin of the team can allow it. “Sign in again” takes it
                away.
            </p>
            <Button
                variant="outline"
                disabled={processing}
                onClick={() =>
                    post(`/settings/connections/${server.id}/sign-in`, { preserveScroll: true })
                }
            >
                Sign in to allow questions
            </Button>
            <Problem text={errors.address ?? errors.secret} />
        </div>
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
                hint="They don’t ask you each time. Each report costs a few requests to their model."
                error={error}
                checked={reports}
                onChange={turn}
            />
            <form onSubmit={save} className="space-y-3" hidden={!reports}>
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
