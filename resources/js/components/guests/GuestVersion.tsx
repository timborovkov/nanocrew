import { Link, router } from '@inertiajs/react';

import { Button } from '@/components/ui/button';
import { buttonVariants } from '@/components/ui/button-variants';
import { orSay } from '@/lib/saves';

interface Props {
    /** What everything about the artifact is under. */
    address: string;
    /** Where they see the newest one. */
    home: string;
    shown?: number;
    newest: number;
    onError: (problem: string) => void;
}

/** Says that a version isn't the newest one, and lets an editor bring it back. */
export default function GuestVersion({ address, home, shown, newest, onError }: Props) {
    if (shown === undefined || shown === newest) {
        return null;
    }

    return (
        <div className="flex shrink-0 flex-wrap items-center gap-2 border-b bg-card px-5 py-2 text-body print:hidden">
            <p className="min-w-24 flex-1">
                Version {shown} of {newest}
            </p>
            <Button
                variant="secondary"
                size="sm"
                onClick={() =>
                    router.post(
                        `${address}/versions`,
                        { revision: shown },
                        { ...orSay(onError), preserveState: true },
                    )
                }
            >
                Restore it
            </Button>
            <Link
                href={home}
                preserveState
                className={buttonVariants({ variant: 'ghost', size: 'sm' })}
            >
                Go to the newest
            </Link>
        </div>
    );
}
