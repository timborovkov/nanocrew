import { Link, usePage } from '@inertiajs/react';
import { CodeXmlIcon } from 'lucide-react';

import BesideLine, { Doing } from '@/components/chat/BesideLine';
import StopWork from '@/components/chat/StopWork';
import { BESIDE, besideAddress } from '@/lib/beside';
import { AGENTS } from '@/lib/coding';
import { codedFor, codingState, describeStep, isCoding } from '@/lib/coding-sessions';
import { useElapsed } from '@/lib/elapsed';
import { reveal } from '@/lib/reveal';
import type { CodingSession } from '@/lib/types';

/** One line for a coding agent: what it works on, what it does now, and what came of it. */
export default function CodingLine({ session }: { session: CodingSession }) {
    const { url } = usePage();
    const { id, state, can, now, pull } = session;
    const isWorking = isCoding(session);
    const name = reveal(session.name);

    return (
        <BesideLine
            opens={{ coding: id }}
            icon={CodeXmlIcon}
            name={name}
            working={isWorking}
            detail={AGENTS[session.agent].name}
            worked={codedFor(useElapsed(session.worked_ms, isWorking))}
            result={
                pull && (
                    <Link
                        href={besideAddress(url, { pull: pull.id })}
                        {...BESIDE}
                        aria-label={`Pull request ${pull.number}`}
                        className="shrink-0 rounded-sm px-1 text-foreground tabular-nums underline-offset-2 outline-none hover:underline focus-visible:ring-2 focus-visible:ring-ring pointer-coarse:py-2.75"
                    >
                        #{pull.number}
                    </Link>
                )
            }
            stop={
                isWorking &&
                can.stop && <StopWork name={name} address={`/coding-sessions/${id}/stop`} />
            }
        >
            {isWorking && now ? (
                <Doing code={now.kind === 'ran'}>{describeStep(now)}</Doing>
            ) : (
                <Doing bad={state === 'unfinished' || state === 'failed'}>
                    {codingState(session)}
                </Doing>
            )}
        </BesideLine>
    );
}
