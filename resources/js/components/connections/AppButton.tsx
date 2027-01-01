import { CheckIcon } from 'lucide-react';

import AppLogo from '@/components/connections/AppLogo';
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
            id={`app-${app.id}`}
            type="button"
            onClick={onPick}
            className="flex h-full min-h-22 w-full items-center gap-3 rounded-xl bg-card p-3 text-left outline-none transition-colors hover:bg-accent focus-visible:ring-3 focus-visible:ring-ring/50"
        >
            <AppLogo app={app.id} name={app.name} className="size-10" />
            <span className="min-w-0 flex-1">
                <span className="flex items-baseline justify-between gap-2">
                    <span className="truncate text-body font-medium">{app.name}</span>
                    {connected ? (
                        <span className="flex shrink-0 items-center gap-1 self-center text-label text-status-working">
                            <CheckIcon className="size-3.5" />
                            Connected
                        </span>
                    ) : (
                        setUp && (
                            <span className="shrink-0 text-label text-muted-foreground">
                                {setUp}
                            </span>
                        )
                    )}
                </span>
                {/* Always two lines at most, so the tiles of a row are alike... */}
                <span className="line-clamp-2 text-body-sm text-muted-foreground">
                    {connected ? 'Add another account' : app.about}
                </span>
            </span>
        </button>
    );
}
