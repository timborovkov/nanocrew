import { Link, usePage } from '@inertiajs/react';
import { FileChartColumnIcon } from 'lucide-react';

import ChatCard from '@/components/chat/ChatCard';
import ToolLine from '@/components/chat/ToolLine';
import PageBlocks from '@/components/pages/PageBlocks';
import { buttonVariants } from '@/components/ui/button-variants';
import { shortTitle } from '@/lib/pages';
import type { ListedPage } from '@/lib/pages';
import { reveal } from '@/lib/reveal';
import { shortTime } from '@/lib/time';

interface Props {
    id: number;
    /** Whether the nano just made it, which is worth more than a line. */
    made: boolean;
}

/** A page in the chat, always as it is now. */
export default function PageCard({ id, made }: Props) {
    const { pages, isShared } = usePage<{ pages?: ListedPage[]; isShared?: boolean }>().props;
    const page = pages?.find((one) => one.id === id);

    if (!page) {
        return <ToolLine icon={FileChartColumnIcon} title="This page was deleted." />;
    }

    const title = reveal(page.title);
    const href = `/pages/${id}`;

    if (!made) {
        return (
            <ToolLine
                icon={FileChartColumnIcon}
                title={`Changed “${shortTitle(title)}”`}
                status={
                    <Link
                        href={href}
                        aria-label={`Open ${title}`}
                        className="rounded-sm text-link underline underline-offset-3 outline-none hover:decoration-2 focus-visible:ring-2 focus-visible:ring-ring"
                    >
                        Open
                    </Link>
                }
            />
        );
    }

    return (
        <ChatCard
            label={title}
            title={title}
            actions={
                <Link
                    href={href}
                    aria-label={`Open ${title}`}
                    className={buttonVariants({ variant: 'secondary', size: 'sm' })}
                >
                    Open page
                </Link>
            }
        >
            <p>
                Page ·{' '}
                {page.shared
                    ? 'Anyone with the link'
                    : isShared
                      ? 'Everyone in this space'
                      : 'Only you'}{' '}
                · {shortTime(page.saved_at)}
            </p>
            {page.preview && (
                // Only to look at, so nothing in here can be used by itself...
                <div
                    inert
                    className="mt-3 max-h-60 overflow-hidden mask-b-from-60% text-foreground"
                >
                    <div className="[zoom:0.8]">
                        <PageBlocks blocks={page.preview} pictures={`${href}/pictures/`} />
                    </div>
                </div>
            )}
        </ChatCard>
    );
}
