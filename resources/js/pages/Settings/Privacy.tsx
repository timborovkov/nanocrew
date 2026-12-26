import { Head, usePage } from '@inertiajs/react';
import { useId } from 'react';
import type { ReactNode } from 'react';

import Setting from '@/components/settings/Setting';
import Intro from '@/components/settings/Intro';
import CodeText from '@/components/CodeText';
import LibrariesSwitch from '@/components/settings/LibrariesSwitch';
import type { SharedProps } from '@/lib/types';

const GUIDE = 'https://github.com/timborovkov/nanocrew/blob/main/docs/telemetry.md';

const OFF = {
    setting: 'It’s off on this install.',
    do_not_track: 'It’s off, because DO_NOT_TRACK is set on this server.',
    development: 'It’s off, because Nanocrew runs for development here.',
};

interface Props {
    /** Why no usage report goes out, if none does. */
    usageOff: keyof typeof OFF | null;
    /** What today's would be. Only for whoever runs the install. */
    report: Record<string, unknown> | null;
    /** The last day that was reported, also only for them. */
    reportedDay: string | null;
    /** The host that gets errors, if one is set. */
    errorsTo: string | null;
    /** The host that gets what models are asked and answer. */
    tracesTo: string | null;
    /** Whether artifacts may load libraries and fonts from other sites. */
    loadsLibraries: boolean;
}

/** What this install sends about itself, and to whom. */
export default function Privacy(props: Props) {
    const { usageOff, report, reportedDay, errorsTo, tracesTo, loadsLibraries } = props;
    const { runsInstall } = usePage<SharedProps>().props;

    return (
        <>
            <Head title="Privacy" />
            <Intro>What this install sends to others, and to whom.</Intro>
            <Part title="AI traces">
                {tracesTo ? (
                    <p>
                        <strong className="font-medium">
                            What everyone here writes to their nanos, and what nanos read and
                            answer, also goes to <Host name={tracesTo} />.
                        </strong>{' '}
                        Whoever runs this install set that up, and whoever can open that service can
                        read it. Keys and passwords are left out as far as Nanocrew can recognise
                        them.
                    </p>
                ) : (
                    <p>
                        Off. What you write goes to no service that records what models are asked.
                        {runsInstall && ' You can set one up on the server.'}
                    </p>
                )}
            </Part>
            <Part title="Error reports">
                {errorsTo ? (
                    <p>
                        When something goes wrong in Nanocrew, <Host name={errorsTo} /> hears what
                        kind of error it was and where in the code. Not who it happened to or what
                        they wrote.
                    </p>
                ) : (
                    <p>
                        Off. Errors stay in this server’s log.
                        {runsInstall && ' You can send them to a Sentry account of your own.'}
                    </p>
                )}
            </Part>
            <Part title="Usage report">
                <p>
                    {usageOff ? (
                        OFF[usageOff]
                    ) : (
                        <>
                            Once a day, this install tells the people who make Nanocrew which models
                            it used, how many tokens that took, which well-known apps are connected,
                            roughly how many people and nanos it has, and which errors came up. No
                            names, nothing anyone wrote and no email addresses.
                        </>
                    )}
                </p>
                {runsInstall && !usageOff && (
                    <p>
                        To turn it off, set <code className="font-mono">TELEMETRY=off</code> on the
                        server and restart it.
                    </p>
                )}
                {report && !usageOff && <Report report={report} lastDay={reportedDay} />}
            </Part>
            <Part title="Artifacts">
                <p>
                    {loadsLibraries
                        ? 'Slides, games and other HTML that nanos make can load libraries and fonts from a few well-known sites, such as cdnjs and Google Fonts. A site that’s used sees the IP address of whoever opens it.'
                        : 'Slides, games and other HTML that nanos make load nothing from other sites.'}
                </p>
                {runsInstall && <LibrariesSwitch isOn={loadsLibraries} />}
            </Part>
            <p className="border-t pt-8 text-body">
                <a
                    href={GUIDE}
                    target="_blank"
                    rel="noreferrer"
                    className="text-link underline underline-offset-4"
                >
                    Everything that’s sent, and how to change it
                </a>
            </p>
        </>
    );
}

function Part({ title, children }: { title: string; children: ReactNode }) {
    const id = useId();

    return (
        <Setting id={id} title={title} className="space-y-3 text-body">
            {children}
        </Setting>
    );
}

function Host({ name }: { name: string }) {
    return <span className="font-mono text-body-sm wrap-anywhere">{name}</span>;
}

/** Exactly what's sent, letter for letter. */
function Report({ report, lastDay }: { report: Record<string, unknown>; lastDay: string | null }) {
    const text = JSON.stringify(report, null, 2);

    return (
        <div className="space-y-2">
            <p id="report" className="text-body-sm text-muted-foreground">
                {lastDay
                    ? `The last report was about ${lastDay}. This is today’s so far:`
                    : 'None was sent yet. This is what today’s would be so far:'}
            </p>
            <pre
                tabIndex={0}
                aria-labelledby="report"
                className="max-h-96 overflow-auto rounded-lg border p-4 font-mono text-body-sm break-words whitespace-pre-wrap outline-none focus-visible:ring-3 focus-visible:ring-ring/50"
            >
                <CodeText language="json">{text}</CodeText>
            </pre>
        </div>
    );
}
