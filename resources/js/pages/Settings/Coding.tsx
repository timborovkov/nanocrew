import { Head, router } from '@inertiajs/react';
import { useState } from 'react';

import Workplaces from '@/components/coding/Workplaces';
import OpenTerminal from '@/components/computer/OpenTerminal';
import ConfirmButton from '@/components/ConfirmButton';
import Problem from '@/components/Problem';
import Intro from '@/components/settings/Intro';
import Setting from '@/components/settings/Setting';
import { CODING_STATES } from '@/lib/coding';
import type { CodingState, Workplace } from '@/lib/coding';
import { ifOffline } from '@/lib/saves';
import type { Pickable } from '@/lib/types';

const TERMINAL = '/settings/coding/terminal';
const STARTING =
    'Connecting. If the coding computer is off, it starts first, which can take a few minutes.';

interface Props {
    coding: CodingState;
    workplaces: Workplace[];
    nanos: Pickable[];
}

export default function Coding({ coding, workplaces, nanos }: Props) {
    const [problem, setProblem] = useState<string>();
    const isThere = coding === 'signed_out' || coding === 'signed_in';

    function remove() {
        setProblem(undefined);
        router.delete('/settings/coding', { preserveScroll: true, ...ifOffline(setProblem) });
    }

    return (
        <>
            <Head title="Coding" />
            <Intro>
                Claude Code runs on a computer of its own, apart from your nanos’. You sign in there
                once, with your own account. No nano can open that computer or read the sign-in.
            </Intro>
            <Setting
                id="claude-code"
                title="Claude Code"
                about="Only you can use it, also in a shared space. What it does counts towards your plan with Anthropic."
            >
                <Problem text={problem} className="mb-4" />
                <div className="flex flex-wrap items-center gap-x-4 gap-y-3 rounded-xl border px-4 py-3">
                    <p role="status" className="min-w-32 flex-1 text-body">
                        {CODING_STATES[coding]}
                    </p>
                    <div className="flex flex-wrap gap-2">
                        {coding !== 'offline' && (
                            <OpenTerminal
                                label={coding === 'signed_in' ? 'Sign in again' : 'Sign in'}
                                variant={coding === 'signed_in' ? 'outline' : 'default'}
                                path={`${TERMINAL}?sign_in=true`}
                                title="Sign in to Claude Code"
                                about="Open the link it shows, sign in there, and paste the code here if it asks for one."
                                starting={STARTING}
                            />
                        )}
                        {coding !== 'offline' && isThere && (
                            <OpenTerminal
                                path={`${TERMINAL}?sign_in=false`}
                                title="Coding computer"
                                about="Code that Claude Code runs here can see what you type, so never type a password. What you start ends when you close this."
                                starting={STARTING}
                            />
                        )}
                        {isThere && (
                            <ConfirmButton
                                label="Delete"
                                title="Delete the coding computer?"
                                action="Delete"
                                onConfirm={remove}
                            >
                                This deletes everything on it, with the sign-in. To end that at
                                Anthropic too, run <code>claude auth logout</code> in its terminal
                                first.
                            </ConfirmButton>
                        )}
                    </div>
                </div>
                {coding === 'offline' && (
                    <p className="mt-3 text-body text-muted-foreground">
                        Claude Code needs the internet, and nanos’ computers have none here. Whoever
                        runs this install can turn it on for all of them with{' '}
                        <code>SANDBOX_NETWORK</code>.{' '}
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
                )}
            </Setting>
            {isThere && <Workplaces workplaces={workplaces} nanos={nanos} />}
        </>
    );
}
