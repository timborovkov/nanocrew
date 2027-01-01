import { Link } from '@inertiajs/react';
import type { ReactNode } from 'react';

import PublicList from '@/components/connections/PublicList';
import { Button } from '@/components/ui/button';
import { buttonVariants } from '@/components/ui/button-variants';
import { CUSTOM } from '@/lib/connections';
import type { Found, Preset } from '@/lib/connections';

interface Props {
    /** What's typed above the list of apps. */
    search: string;
    found?: Found;
    onPick: (preset: Preset) => void;
    /** Looks for the same at Composio, if this person can use that. */
    onComposio?: () => void;
}

/** How to connect what isn't in our list, each way with what it's for. */
export default function OtherWays({ search, found, onPick, onComposio }: Props) {
    return (
        <section aria-labelledby="other-ways" className="mt-10">
            <h2 id="other-ways" className="mb-1 text-heading3 font-medium">
                Can’t find your app?
            </h2>
            <p className="mb-3 text-body-sm text-muted-foreground">
                There are other ways to connect it.
            </p>
            <ul className="divide-y rounded-xl border">
                {onComposio && (
                    <Way
                        title="Look at Composio"
                        about="It has hundreds more apps, each with a click and a sign-in."
                        action={
                            <Button variant="outline" onClick={onComposio}>
                                Search Composio
                            </Button>
                        }
                    />
                )}
                <Way
                    title="Search the public list of MCP servers"
                    about="Anyone can add to it, and Nanocrew hasn’t checked what’s in it. What you search for is sent to registry.modelcontextprotocol.io."
                >
                    <PublicList search={search} found={found} onPick={onPick} />
                </Way>
                <Way
                    title="Enter the address of an MCP server"
                    about="If the service gave you one, or you run it yourself."
                    action={
                        <Button id="own-address" variant="outline" onClick={() => onPick(CUSTOM)}>
                            Enter an address
                        </Button>
                    }
                />
                <Way
                    title="Add an API"
                    about="If the service has no MCP server, but an OpenAPI description."
                    action={
                        <Link
                            href="/settings/connections/apis/new"
                            className={buttonVariants({ variant: 'outline' })}
                        >
                            Add an API
                        </Link>
                    }
                />
            </ul>
        </section>
    );
}

interface WayProps {
    title: string;
    about: string;
    action?: ReactNode;
    children?: ReactNode;
}

function Way({ title, about, action, children }: WayProps) {
    return (
        <li className="p-4">
            <div className="flex flex-col items-start gap-3 sm:flex-row sm:items-center sm:gap-6">
                <div className="min-w-0 flex-1 wrap-anywhere">
                    <h3 className="text-body font-medium">{title}</h3>
                    <p className="text-body-sm text-muted-foreground">{about}</p>
                </div>
                {action}
            </div>
            {children}
        </li>
    );
}
