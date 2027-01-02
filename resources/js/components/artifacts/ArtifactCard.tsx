import { usePage } from '@inertiajs/react';
import { FileChartColumnIcon } from 'lucide-react';
import { useEffect, useRef } from 'react';

import ArtifactLink from '@/components/artifacts/ArtifactLink';
import { KIND_ICONS } from '@/components/artifacts/kindIcon';
import ChatCard from '@/components/chat/ChatCard';
import ToolLine from '@/components/chat/ToolLine';
import CodeText from '@/components/CodeText';
import PageBlocks from '@/components/pages/PageBlocks';
import PageText from '@/components/pages/PageText';
import { buttonVariants } from '@/components/ui/button-variants';
import { asImage, KINDS } from '@/lib/artifacts';
import type { Opened } from '@/lib/artifacts';
import { shortTitle } from '@/lib/pages';
import type { ListedPage, OwnPage } from '@/lib/pages';
import { reveal } from '@/lib/reveal';
import { shortTime } from '@/lib/time';
import type { SharedProps } from '@/lib/types';

interface Props {
    id: number;
    /** Whether the nano just made it, which is worth more than a line. */
    made: boolean;
}

/** What the pages with a chat on them have. */
interface Around extends SharedProps {
    pages?: ListedPage[];
    isShared?: boolean;
    /** What's open over the whole screen, or beside the chat. */
    page?: OwnPage;
    artifact?: Opened | null;
}

/** The link is gone while its artifact is open, so whoever pressed it gets it back afterwards. */
function useWayBack(isOpen: boolean) {
    const link = useRef<HTMLAnchorElement>(null);
    const wasPressed = useRef(false);

    useEffect(() => {
        if (isOpen || !wasPressed.current) {
            return;
        }

        wasPressed.current = false;

        // Someone who has moved on to something else stays there...
        if (document.activeElement === document.body) {
            link.current?.focus();
        }
    }, [isOpen]);

    return {
        ref: link,
        onClick: () => {
            wasPressed.current = true;
        },
    };
}

/** Something a nano made, in the chat, always as it is now. */
export default function ArtifactCard({ id, made }: Props) {
    const { pages, isShared, page: alone, artifact } = usePage<Around>().props;
    const page = pages?.find((one) => one.id === id);
    // It's right beside the chat then, so there's no need for it twice...
    const isOpen = (artifact?.page ?? alone)?.id === id;
    const opens = useWayBack(isOpen);

    if (!page) {
        return <ToolLine icon={FileChartColumnIcon} title="This was deleted." />;
    }

    const title = reveal(page.title);

    if (!made) {
        return (
            <ToolLine
                icon={KIND_ICONS[page.kind]}
                title={`Changed “${shortTitle(title)}”`}
                status={
                    !isOpen && (
                        <ArtifactLink
                            {...opens}
                            id={id}
                            isOthers={page.is_others}
                            aria-label={`Open ${title}`}
                            className="rounded-sm text-link underline underline-offset-3 outline-none hover:decoration-2 focus-visible:ring-2 focus-visible:ring-ring"
                        >
                            Open
                        </ArtifactLink>
                    )
                }
            />
        );
    }

    return (
        <ChatCard
            label={title}
            title={title}
            actions={
                !isOpen && (
                    <ArtifactLink
                        {...opens}
                        id={id}
                        isOthers={page.is_others}
                        aria-label={`Open ${title}`}
                        className={buttonVariants({ variant: 'secondary', size: 'sm' })}
                    >
                        Open
                    </ArtifactLink>
                )
            }
        >
            <p>
                {KINDS[page.kind]} ·{' '}
                {page.shared ? 'Public link' : isShared ? 'Everyone in this space' : 'Only you'} ·{' '}
                {isOpen ? 'Open now' : shortTime(page.saved_at)}
            </p>
            {!isOpen && page.preview && page.preview.length > 0 && (
                // Only to look at, so nothing in here can be used by itself...
                <div inert className="mt-3 text-foreground">
                    <Preview page={page} blocks={page.preview} />
                </div>
            )}
        </ChatCard>
    );
}

function Preview({
    page,
    blocks,
}: {
    page: ListedPage;
    blocks: NonNullable<ListedPage['preview']>;
}) {
    const text = blocks[0]?.kind === 'text' ? blocks[0].text : '';

    if (page.kind === 'drawing') {
        return (
            <div data-theme="light" className="rounded-lg bg-background p-3">
                <img src={asImage(text)} alt="" className="max-h-52 w-full object-contain" />
            </div>
        );
    }

    if (page.kind === 'code') {
        return (
            <pre className="max-h-40 overflow-hidden mask-b-from-60% font-mono text-label whitespace-pre">
                <CodeText language={page.language ?? undefined}>{text}</CodeText>
            </pre>
        );
    }

    return (
        <div className="max-h-60 overflow-hidden mask-b-from-60%">
            <div className="[zoom:0.8]">
                {page.kind === 'document' ? (
                    <PageText text={text} title="h2" />
                ) : (
                    <PageBlocks blocks={blocks} pictures={`/pages/${page.id}/pictures/`} />
                )}
            </div>
        </div>
    );
}
