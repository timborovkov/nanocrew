import AppLogo from '@/components/connections/AppLogo';
import { AGENTS } from '@/lib/coding';
import type { CodingAgent } from '@/lib/coding';

/** Which coding agent it is, at a glance. Its name is beside it. */
export default function AgentLogo({
    agent,
    className,
}: {
    agent: CodingAgent;
    className?: string;
}) {
    const { logo, name } = AGENTS[agent];

    return <AppLogo app={logo} name={name} className={className} />;
}
