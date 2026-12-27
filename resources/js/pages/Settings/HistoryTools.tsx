import { Head } from '@inertiajs/react';

import ServerTools from '@/components/connections/ServerTools';
import BackTo from '@/components/settings/BackTo';
import Intro from '@/components/settings/Intro';
import type { ServerTool } from '@/lib/types';

interface Props {
    /** The service it is. */
    name: string;
    serverId: number;
    tools: ServerTool[];
}

/** What nanos look things up with in the work history. */
export default function HistoryTools({ name, serverId, tools }: Props) {
    return (
        <div className="space-y-4">
            <Head title={`${name}’s tools`} />
            <BackTo href="/settings/history" label="Work history" />
            <h2 className="text-heading2 font-semibold">{name}’s tools</h2>
            <Intro>
                Your nanos look things up there with these. Reports don’t go by the rules below. You
                turn those off under Work history.
            </Intro>
            <ServerTools serverId={serverId} tools={tools} />
        </div>
    );
}
