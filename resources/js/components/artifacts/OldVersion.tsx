import { Link, router, usePage } from '@inertiajs/react';

import { Button } from '@/components/ui/button';
import { buttonVariants } from '@/components/ui/button-variants';
import type { Opened } from '@/lib/artifacts';
import { orSay } from '@/lib/saves';
import type { OpenedSideChat } from '@/lib/types';

interface Props {
    artifact: Opened;
    /** Whether it's open beside the chat. */
    beside: boolean;
    /** Where its newest version is. */
    newest: string;
    onError: (problem: string) => void;
}

/** Says that a version isn't the newest one, and offers to bring it back. */
export default function OldVersion({ artifact, beside, newest, onError }: Props) {
    const { page, shown, mayManage } = artifact;
    const { sideChat } = usePage<{ sideChat?: OpenedSideChat | null }>().props;

    if (shown.number === page.revision) {
        return null;
    }

    return (
        <div className="flex shrink-0 flex-wrap items-center gap-2 border-b bg-card px-5 py-2 text-body print:hidden">
            <p className="min-w-24 flex-1">
                Version {shown.number} of {page.revision}
            </p>
            {mayManage && (
                <Button
                    variant="secondary"
                    size="sm"
                    onClick={() =>
                        router.post(
                            `/pages/${page.id}/versions`,
                            { revision: shown.number, beside, side_chat: sideChat?.id },
                            { ...orSay(onError), preserveState: true },
                        )
                    }
                >
                    Restore it
                </Button>
            )}
            <Link
                href={newest}
                preserveState
                className={buttonVariants({ variant: 'ghost', size: 'sm' })}
            >
                Go to the newest
            </Link>
        </div>
    );
}
