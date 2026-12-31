import { Head, router } from '@inertiajs/react';
import { useState } from 'react';

import AgentLogo from '@/components/coding/AgentLogo';
import Workplaces from '@/components/coding/Workplaces';
import OpenTerminal from '@/components/computer/OpenTerminal';
import ConfirmButton from '@/components/ConfirmButton';
import Problem from '@/components/Problem';
import Intro from '@/components/settings/Intro';
import Setting from '@/components/settings/Setting';
import { AGENTS, AGENT_KEYS, SIGN_IN_PATH, STARTING } from '@/lib/coding';
import type { CodingAgent, CodingState, Workplace } from '@/lib/coding';
import { ifOffline } from '@/lib/saves';
import type { Pickable } from '@/lib/types';

const TERMINAL = '/settings/coding/terminal';

interface Props {
    coding: CodingState;
    signed_in: CodingAgent[];
    workplaces: Workplace[];
    nanos: Pickable[];
}

export default function Coding({ coding, signed_in: signedIn, workplaces, nanos }: Props) {
    return (
        <>
            <Head title="Coding" />
            <Intro>
                Coding agents run on a computer of their own, apart from your nanos’. You sign in
                there once, with your own accounts. No nano can open that computer or read the
                sign-ins.
            </Intro>
            <Setting
                id="agents"
                title="Coding agents"
                about="Sign in to the ones you have an account for. Only you can use them, also in a shared space."
            >
                {coding === 'offline' ? (
                    <Offline />
                ) : (
                    <ul className="divide-y overflow-hidden rounded-xl border">
                        {AGENT_KEYS.map((agent) => (
                            <AgentRow
                                key={agent}
                                agent={agent}
                                isSignedIn={signedIn.includes(agent)}
                            />
                        ))}
                    </ul>
                )}
            </Setting>
            {/* A nano can add one before anyone signed in... */}
            {(coding === 'ready' || workplaces.length > 0) && (
                <Workplaces signedIn={signedIn} workplaces={workplaces} nanos={nanos} />
            )}
            {coding === 'ready' && <Computer />}
        </>
    );
}

function AgentRow({ agent, isSignedIn }: { agent: CodingAgent; isSignedIn: boolean }) {
    const { name, plan, signIn } = AGENTS[agent];

    return (
        <li className="flex flex-wrap items-center gap-x-4 gap-y-3 px-4 py-3">
            <AgentLogo agent={agent} />
            <div className="min-w-44 flex-1">
                <p className="text-body font-medium">{name}</p>
                <p className="text-body-sm text-muted-foreground">
                    <span role="status">{isSignedIn ? 'Signed in.' : 'Not signed in.'}</span> {plan}
                </p>
            </div>
            <OpenTerminal
                label={isSignedIn ? 'Sign in again' : 'Sign in'}
                variant="outline"
                path={`${SIGN_IN_PATH}${agent}`}
                title={`Sign in to ${name}`}
                about={signIn}
                starting={STARTING}
            />
        </li>
    );
}

function Offline() {
    return (
        <p className="text-body text-muted-foreground">
            Coding agents need the internet, and nanos’ computers have none here. Whoever runs this
            install can turn it on for all of them with <code>SANDBOX_NETWORK</code>.{' '}
            <a
                className="text-link underline"
                href="https://github.com/timborovkov/nanocrew/blob/main/docs/computers.md#internet-access"
                target="_blank"
                rel="noopener noreferrer"
            >
                Read what that means first
            </a>
            .
        </p>
    );
}

/** The computer all of them run on. */
function Computer() {
    const [problem, setProblem] = useState<string>();

    function remove() {
        setProblem(undefined);
        router.delete('/settings/coding', { preserveScroll: true, ...ifOffline(setProblem) });
    }

    return (
        <Setting
            id="coding-computer"
            title="Coding computer"
            about="All of your coding agents run on it. Its terminal is for looking around, or for updating one."
        >
            <Problem text={problem} className="mb-4" />
            <div className="flex flex-wrap gap-2">
                <OpenTerminal
                    path={TERMINAL}
                    title="Coding computer"
                    about="Code that agents run here can see what you type, so never type a password. What you start ends when you close this."
                    starting={STARTING}
                />
                <ConfirmButton
                    label="Delete"
                    title="Delete the coding computer?"
                    action="Delete"
                    onConfirm={remove}
                >
                    This deletes everything on it, with the sign-ins. To end those at each company
                    too,{' '}
                    <a
                        className="text-link underline"
                        href="https://github.com/timborovkov/nanocrew/blob/main/docs/coding.md#sign-out"
                        target="_blank"
                        rel="noopener noreferrer"
                    >
                        sign out first
                    </a>
                    .
                </ConfirmButton>
            </div>
        </Setting>
    );
}
