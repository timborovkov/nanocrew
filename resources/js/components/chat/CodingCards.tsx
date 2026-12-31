import { Link, usePage } from '@inertiajs/react';
import { GitPullRequestArrowIcon } from 'lucide-react';

import { Doing } from '@/components/chat/BesideLine';
import StopWork from '@/components/chat/StopWork';
import AgentLogo from '@/components/coding/AgentLogo';
import WorkplaceLink from '@/components/coding/WorkplaceLink';
import { buttonVariants } from '@/components/ui/button-variants';
import { BESIDE, besideAddress } from '@/lib/beside';
import { AGENTS } from '@/lib/coding';
import {
    byWorkplace,
    codedFor,
    codingState,
    describeStep,
    isCoding,
    isCodingOrWaits,
} from '@/lib/coding-sessions';
import { useElapsed } from '@/lib/elapsed';
import { reveal } from '@/lib/reveal';
import type { CodingSession } from '@/lib/types';
import { cn } from '@/lib/utils';

/** The coding agents a nano sent off, on one card for each code workplace. */
export default function CodingCards({ sessions }: { sessions: CodingSession[] }) {
    return byWorkplace(sessions).map(({ workplace, repository, sessions: here }) => (
        <section
            key={`${workplace} ${repository}`}
            aria-label={`Coding agents in ${reveal(workplace)}`}
            data-from="card"
            data-enter
            className="chat-card overflow-hidden p-0"
        >
            <div className="flex items-center justify-between gap-3 border-b px-4 py-2 pointer-coarse:py-0.5">
                <WorkplaceLink workplace={workplace} repository={repository} />
                <span className="hidden shrink-0 text-label text-muted-foreground sm:inline">
                    Code workplace
                </span>
            </div>
            <ul className="divide-y">
                {here.map((session) => (
                    <CodingRow key={session.id} session={session} />
                ))}
            </ul>
        </section>
    ));
}

/** One agent: what it works on, who it is, and what it does now or what came of it. */
function CodingRow({ session }: { session: CodingSession }) {
    const { url } = usePage();
    const { id, agent, state, can, now, pull } = session;
    const isWorking = isCoding(session);
    const name = reveal(session.name);
    const worked = codedFor(session, useElapsed(session.worked_ms, isWorking));

    return (
        <li className="relative flex items-center gap-3 px-4 py-3">
            <AgentLogo agent={agent} />
            <div className="min-w-0 flex-1">
                <div className="flex items-baseline gap-2">
                    {/* The whole row opens it... */}
                    <Link
                        href={besideAddress(url, { coding: id })}
                        {...BESIDE}
                        className="min-w-0 truncate font-medium underline-offset-2 outline-none after:absolute after:inset-0 hover:underline focus-visible:after:inset-ring-2 focus-visible:after:inset-ring-ring"
                    >
                        {name}
                    </Link>
                    {worked && (
                        <span className="ml-auto shrink-0 text-label text-muted-foreground tabular-nums">
                            {worked}
                        </span>
                    )}
                </div>
                <p className="flex items-baseline gap-1.5 text-body-sm text-muted-foreground">
                    <span className="shrink-0">{AGENTS[agent].name}</span>
                    <span aria-hidden="true">·</span>
                    <span
                        className={cn(
                            'flex min-w-0',
                            // The light has the colour of the card...
                            isWorking && 'shimmer [--background:var(--popover)]',
                        )}
                    >
                        {isWorking && now ? (
                            <Doing code={now.kind === 'ran'}>{describeStep(now)}</Doing>
                        ) : (
                            <Doing bad={state === 'unfinished' || state === 'failed'}>
                                {codingState(session)}
                            </Doing>
                        )}
                    </span>
                </p>
            </div>
            {pull && (
                <Link
                    href={besideAddress(url, { pull: pull.id })}
                    {...BESIDE}
                    aria-label={`Pull request ${pull.number}`}
                    className={cn(
                        buttonVariants({ variant: 'outline', size: 'sm' }),
                        'relative tabular-nums',
                    )}
                >
                    <GitPullRequestArrowIcon />#{pull.number}
                </Link>
            )}
            {isCodingOrWaits(session) && can.stop && (
                <span className="relative">
                    <StopWork name={name} address={`/coding-sessions/${id}/stop`} framed />
                </span>
            )}
        </li>
    );
}
