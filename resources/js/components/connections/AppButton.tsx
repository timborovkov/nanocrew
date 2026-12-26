import { PlusIcon } from 'lucide-react';

import AppLogo from '@/components/connections/AppLogo';
import { Badge } from '@/components/ui/badge';
import type { App } from '@/lib/connections';

interface Props {
    app: Pick<App, 'id' | 'name' | 'about'>;
    /** Another account of it can still be connected. */
    connected?: boolean;
    /** What it takes before the first sign-in, if a click isn't enough. */
    setUp?: string | null;
    onPick: () => void;
}

/** An app to pick from a list. */
export default function AppButton({ app, connected, setUp, onPick }: Props) {
    return (
        <button
            type="button"
            onClick={onPick}
            className="flex h-full w-full items-center gap-3 rounded-xl border p-3 text-left outline-none transition-colors hover:bg-accent focus-visible:border-ring focus-visible:ring-3 focus-visible:ring-ring/50"
        >
            <AppLogo app={app.id} name={app.name} className="size-10" />
            <span className="min-w-0 flex-1">
                <span className="flex w-full items-center justify-between gap-2 text-body font-medium">
                    {app.name}
                    {connected ? (
                        <Badge variant="secondary">Connected</Badge>
                    ) : (
                        setUp && (
                            <span className="shrink-0 text-label font-normal text-muted-foreground">
                                {setUp}
                            </span>
                        )
                    )}
                </span>
                <span className="line-clamp-3 text-body-sm text-muted-foreground">{app.about}</span>
                {connected && (
                    <span className="mt-1 flex items-center gap-1 text-body-sm font-medium">
                        <PlusIcon className="size-4" />
                        Add another account
                    </span>
                )}
            </span>
        </button>
    );
}
