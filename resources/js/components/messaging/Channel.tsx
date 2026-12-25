import { ChevronDownIcon } from 'lucide-react';
import { useState } from 'react';
import type { ReactNode } from 'react';

import { channelStatus } from '@/lib/channels';
import type { ChannelState } from '@/lib/channels';

interface Props extends ChannelState {
    name: string;
    about: string;
    managed: boolean;
    children: ReactNode;
}

/** One way to write to nanos from elsewhere. It opens by itself when something there needs them. */
export default function Channel({ name, about, managed, children, ...state }: Props) {
    const [chosen, setChosen] = useState<boolean>();

    return (
        <details
            open={chosen ?? state.needsYou}
            onToggle={(event) => setChosen(event.currentTarget.open)}
            className="group/channel"
        >
            <summary className="-mx-2 flex cursor-pointer list-none items-center gap-3 rounded-lg px-2 py-3 outline-none hover:bg-accent/60 focus-visible:ring-2 focus-visible:ring-ring [&::-webkit-details-marker]:hidden">
                <h2 className="min-w-0 flex-1 text-body font-medium">{name}</h2>
                <span
                    className={`text-body-sm ${state.needsYou ? 'font-medium' : 'text-muted-foreground'}`}
                >
                    {channelStatus(state)}
                </span>
                <ChevronDownIcon className="size-4 shrink-0 text-muted-foreground transition-transform group-open/channel:rotate-180" />
            </summary>
            <div className="space-y-4 pt-1 pb-6">
                <p className="text-body text-muted-foreground">{about}</p>
                {!state.isSetUp && !managed && (
                    <p className="text-body">
                        {name} isn’t set up yet. Whoever installed Nanocrew can do that here.
                    </p>
                )}
                {children}
            </div>
        </details>
    );
}
