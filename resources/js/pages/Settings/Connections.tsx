import { Head, Link, usePage } from '@inertiajs/react';
import { ChevronRightIcon, PlusIcon } from 'lucide-react';
import { useState } from 'react';

import ServerForm from '@/components/connections/ServerForm';
import { Button } from '@/components/ui/button';
import {
    DropdownMenu,
    DropdownMenuContent,
    DropdownMenuItem,
    DropdownMenuTrigger,
} from '@/components/ui/dropdown-menu';
import { PRESETS, toolCount } from '@/lib/connections';
import type { Preset } from '@/lib/connections';
import type { Server, SharedProps } from '@/lib/types';

interface Props {
    servers: Server[];
    redirectAddress: string;
}

export default function Connections({ servers, redirectAddress }: Props) {
    const { flash, props, url } = usePage<SharedProps>();
    const cameFrom = Number(new URLSearchParams(url.split('?')[1]).get('nano'));
    const [adding, setAdding] = useState<Preset | null>(null);
    // Kept, because the page reads its props again soon after it opens, and the message is gone then...
    const [problem] = useState(() => (typeof flash.problem === 'string' ? flash.problem : null));

    return (
        <section aria-labelledby="connections">
            <Head title="Connections" />
            <h2 id="connections" className="mb-1 text-heading3 font-medium">
                Connections
            </h2>
            <p className="mb-4 text-body text-muted-foreground">
                Give your nanos tools from other services, through MCP servers. Only connect ones
                you trust: they see what your nanos send them.
            </p>
            {problem && (
                <p role="alert" className="mb-4 text-body text-destructive">
                    {problem}
                </p>
            )}
            {!adding && servers.length > 0 && (
                <ul className="mb-3 space-y-3">
                    {servers.map((server) => (
                        <ServerRow key={server.id} server={server} />
                    ))}
                </ul>
            )}
            {adding ? (
                <ServerForm
                    key={adding.id}
                    preset={adding}
                    redirectAddress={redirectAddress}
                    nanoId={props.crew.find(({ id }) => id === cameFrom)?.id}
                    onClose={() => setAdding(null)}
                />
            ) : (
                <DropdownMenu>
                    <DropdownMenuTrigger render={<Button variant="outline" />}>
                        <PlusIcon /> Add connection
                    </DropdownMenuTrigger>
                    <DropdownMenuContent className="w-60">
                        {PRESETS.map((preset) => (
                            <DropdownMenuItem key={preset.id} onClick={() => setAdding(preset)}>
                                {preset.name || 'Another server'}
                            </DropdownMenuItem>
                        ))}
                    </DropdownMenuContent>
                </DropdownMenu>
            )}
        </section>
    );
}

function ServerRow({ server }: { server: Server }) {
    const { id, name, host, tools, problem, to_review } = server;

    return (
        <li>
            <Link
                href={`/settings/connections/${id}`}
                className="flex items-center gap-4 rounded-xl border p-3 pl-4 hover:bg-accent"
            >
                <span className="min-w-0 flex-1">
                    <span className="block truncate text-body font-medium">{name}</span>
                    <span className="block truncate text-body-sm text-muted-foreground">
                        {host}, {toolCount(tools)}
                    </span>
                    {problem && (
                        <span className="block text-body-sm text-destructive">{problem}</span>
                    )}
                    {to_review > 0 && (
                        <span className="block text-body-sm">
                            {toolCount(to_review)} new or changed
                        </span>
                    )}
                </span>
                <ChevronRightIcon className="size-4 shrink-0 text-muted-foreground" />
            </Link>
        </li>
    );
}
