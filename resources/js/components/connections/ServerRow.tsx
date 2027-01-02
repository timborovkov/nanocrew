import { Link } from '@inertiajs/react';
import { ChevronRightIcon } from 'lucide-react';

import AppLogo from '@/components/connections/AppLogo';
import EndNote from '@/components/connections/EndNote';
import { toolCount } from '@/lib/connections';
import type { App } from '@/lib/connections';
import type { Server } from '@/lib/types';

/** Something that's connected, in a list. It leads to its own page. */
export default function ServerRow({ server, app }: { server: Server; app?: App }) {
    const { id, name, host, tools, problem, failing, end, sign_in, to_review } = server;

    return (
        <li>
            <Link
                href={`/settings/connections/${id}`}
                className="flex h-full items-center gap-3 rounded-xl border p-3 outline-none transition-colors hover:bg-accent focus-visible:border-ring focus-visible:ring-3 focus-visible:ring-ring/50"
            >
                <AppLogo app={app?.id ?? server.managed_app} name={name} className="size-10" />
                <span className="min-w-0 flex-1">
                    <span className="block truncate text-body font-medium">{name}</span>
                    <span className="block truncate text-body-sm text-muted-foreground">
                        {toolCount(tools)}, {sign_in === 'managed' ? 'through Composio' : host}
                    </span>
                    {problem && (
                        <span className="block text-body-sm text-destructive">{problem}</span>
                    )}
                    {!problem && failing && (
                        <span className="block text-body-sm text-warning">
                            Its key keeps failing
                        </span>
                    )}
                    {!problem && end?.soon && (
                        <span className="block text-body-sm">
                            <EndNote end={end} />
                        </span>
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
