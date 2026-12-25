import { Head, Link, router } from '@inertiajs/react';
import { ChevronLeftIcon, MessageCircleIcon, PinIcon, PrinterIcon, XIcon } from 'lucide-react';
import { useState } from 'react';

import BackCloses from '@/components/BackCloses';
import Glyph from '@/components/Glyph';
import PageArticle from '@/components/pages/PageArticle';
import PageChat from '@/components/pages/PageChat';
import PageMenu from '@/components/pages/PageMenu';
import ShareButton from '@/components/pages/ShareButton';
import VersionsMenu from '@/components/pages/VersionsMenu';
import Problem from '@/components/Problem';
import { Button } from '@/components/ui/button';
import { buttonVariants } from '@/components/ui/button-variants';
import { useListProps } from '@/lib/feed';
import type { Block, OwnPage, Version } from '@/lib/pages';
import { RECORD_PROPS } from '@/lib/records';
import type { ListView } from '@/lib/records';
import { reveal } from '@/lib/reveal';
import { orSay } from '@/lib/saves';
import type { Chat, Nano, Service } from '@/lib/types';
import { cn } from '@/lib/utils';

interface Props {
    page: OwnPage;
    /** The version on screen. */
    shown: { number: number; saved_at: string; blocks: Block[] };
    /** What's in the lists on it, by block. */
    views: ListView[];
    versions: Version[];
    nano: Nano;
    chat: Chat;
    services: Service[];
    /** Whether this person may share, rename, restore and delete it. */
    mayManage: boolean;
}

export default function Show(props: Props) {
    const { page, shown, views, versions, nano, chat, services, mayManage } = props;
    const [chatOpen, setChatOpen] = useState(false);
    const [error, setError] = useState<string>();
    const isOld = shown.number !== page.revision;

    useListProps(RECORD_PROPS, [...new Set(views.flatMap(({ reads }) => reads))], page.id);

    return (
        <>
            <Head title={reveal(page.title)} />
            <div className="flex min-w-0 flex-1 flex-col print:block">
                <header className="app-bar flex shrink-0 items-center gap-1 border-b px-3 print:hidden">
                    <Link
                        href={`/nanos/${nano.id}`}
                        aria-label={`Back to ${nano.name}`}
                        className={buttonVariants({ variant: 'ghost', size: 'icon' })}
                    >
                        <ChevronLeftIcon />
                    </Link>
                    <p className="flex min-w-0 flex-1 items-center gap-1.5 text-body font-medium">
                        <span className="truncate">{reveal(page.title)}</span>
                        {page.pinned && (
                            <PinIcon
                                role="img"
                                aria-label="Pinned"
                                className="size-3.5 shrink-0 text-muted-foreground"
                            />
                        )}
                    </p>
                    <Button
                        variant="ghost"
                        size="icon"
                        aria-label={`Chat with ${nano.name}`}
                        className="text-muted-foreground lg:hidden"
                        onClick={() => setChatOpen(true)}
                    >
                        <MessageCircleIcon />
                    </Button>
                    <Button
                        variant="ghost"
                        size="icon"
                        aria-label="Print or save as PDF"
                        className="text-muted-foreground max-sm:hidden"
                        onClick={() => window.print()}
                    >
                        <PrinterIcon />
                    </Button>
                    <VersionsMenu
                        pageId={page.id}
                        versions={versions}
                        shown={shown.number}
                        newest={page.revision}
                    />
                    <PageMenu page={page} mayManage={mayManage} onError={setError} />
                    {mayManage && (
                        <ShareButton
                            page={page}
                            shown={shown.number}
                            nanoName={nano.name}
                            hasLists={views.length > 0}
                        />
                    )}
                </header>
                <div className="min-h-0 flex-1 overflow-y-auto print:overflow-visible">
                    <Problem text={error} className="border-b px-5 py-3 print:hidden" />
                    {isOld && (
                        <div className="flex flex-wrap items-center gap-2 border-b bg-card px-5 py-3 text-body print:hidden">
                            <p className="min-w-40 flex-1">This is version {shown.number}.</p>
                            {mayManage && (
                                <Button
                                    variant="secondary"
                                    size="sm"
                                    onClick={() =>
                                        router.post(
                                            `/pages/${page.id}/versions`,
                                            { revision: shown.number },
                                            { ...orSay(setError), preserveState: true },
                                        )
                                    }
                                >
                                    Restore it
                                </Button>
                            )}
                            <Link
                                href={`/pages/${page.id}`}
                                preserveState
                                className={buttonVariants({ variant: 'ghost', size: 'sm' })}
                            >
                                Go to the newest
                            </Link>
                        </div>
                    )}
                    <PageArticle
                        title={page.title}
                        savedAt={shown.saved_at}
                        blocks={shown.blocks}
                        pictures={`/pages/${page.id}/pictures/`}
                        lists={{ page: page.id, revision: shown.number, views }}
                    />
                </div>
            </div>
            <aside
                aria-label="Chat"
                className={cn(
                    'app-cover flex-col lg:flex lg:w-[26rem] print:hidden',
                    chatOpen ? 'flex' : 'hidden',
                )}
            >
                {chatOpen && <BackCloses onBack={() => setChatOpen(false)} />}
                <header className="app-bar flex shrink-0 items-center gap-2 border-b px-4">
                    <Glyph
                        seed={nano.glyph}
                        color={nano.color}
                        className="size-6"
                        busy={chat.working}
                    />
                    <h2 className="min-w-0 flex-1 truncate text-body font-medium">{nano.name}</h2>
                    <Button
                        variant="ghost"
                        size="icon"
                        aria-label="Close chat"
                        className="lg:hidden"
                        onClick={() => setChatOpen(false)}
                    >
                        <XIcon />
                    </Button>
                </header>
                <PageChat key={nano.id} nano={nano} chat={chat} services={services} />
            </aside>
        </>
    );
}
