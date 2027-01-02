import { Head, Link, usePage } from '@inertiajs/react';
import { ChevronLeftIcon, MessageCircleIcon, PrinterIcon, XIcon } from 'lucide-react';
import { useState } from 'react';

import ArtifactBar from '@/components/artifacts/ArtifactBar';
import ArtifactView from '@/components/artifacts/ArtifactView';
import CommentsPane from '@/components/artifacts/CommentsPane';
import OldVersion from '@/components/artifacts/OldVersion';
import WentWrong from '@/components/artifacts/WentWrong';
import BackCloses from '@/components/BackCloses';
import Face from '@/components/Face';
import PageChat from '@/components/pages/PageChat';
import Problem from '@/components/Problem';
import { Button } from '@/components/ui/button';
import { buttonVariants } from '@/components/ui/button-variants';
import { fullScreen, listsOf } from '@/lib/artifacts';
import type { Opened } from '@/lib/artifacts';
import type { ArtifactData } from '@/lib/artifact-data';
import { askToFix, dismiss, problemsOf } from '@/lib/artifact-problems';
import { inSpace } from '@/lib/comments';
import type { ArtifactComments } from '@/lib/comments';
import type { ArtifactProblems } from '@/lib/artifact-problems';
import { useArtifactComments, useArtifactData, useListProps } from '@/lib/feed';
import { printArtifact } from '@/lib/frames';
import { suggest } from '@/lib/message';
import { RECORD_PROPS } from '@/lib/records';
import type { ListView } from '@/lib/records';
import { reveal } from '@/lib/reveal';
import type { Chat, Nano, Service, SharedProps } from '@/lib/types';
import { useComments } from '@/lib/use-comments';
import { cn } from '@/lib/utils';

interface Props extends Opened {
    /** What's in the lists on it, by block. */
    views: ListView[];
    /** What it remembers, if it's HTML. */
    artifactData: ArtifactData | null;
    /** What went wrong in it for whoever is looking, if it's HTML. */
    artifactProblems: ArtifactProblems | null;
    /** What people say about it. */
    artifactComments: ArtifactComments | null;
    nano: Nano;
    chat: Chat;
    services: Service[];
}

export default function Show(props: Props) {
    const { page, shown, versions, mayManage, views, artifactData, artifactProblems } = props;
    const { nano, chat, services, artifactComments } = props;
    const { userName } = usePage<SharedProps>().props;
    const commenting = useComments(
        inSpace(page.id),
        useArtifactComments(page.id, artifactComments),
    );
    const [chatOpen, setChatOpen] = useState(false);
    const [asCode, setAsCode] = useState(false);
    const [error, setError] = useState<string>();
    const artifact = { page, shown, versions, mayManage };
    const address = (revision?: number) => fullScreen(page.id, revision);

    const data = useArtifactData(page, artifactData);
    useListProps(RECORD_PROPS, listsOf(views), page.id);

    function ask() {
        setChatOpen(true);
        suggest(`/nanos/${nano.id}`, askToFix(page.id));
    }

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
                    <ArtifactBar
                        artifact={artifact}
                        nanoName={nano.name}
                        hasLists={views.length > 0}
                        data={data}
                        // A page has its title on it too, and that one counts...
                        heading={page.kind === 'page' ? 'p' : 'h1'}
                        asCode={asCode}
                        onAsCode={setAsCode}
                        address={address}
                        onError={setError}
                        comments={commenting}
                    >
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
                            onClick={printArtifact}
                        >
                            <PrinterIcon />
                        </Button>
                    </ArtifactBar>
                </header>
                <Problem text={error} className="border-b px-5 py-3 print:hidden" />
                <OldVersion
                    artifact={artifact}
                    beside={false}
                    newest={address()}
                    onError={setError}
                />
                <div data-scroller className="min-h-0 flex-1 overflow-auto print:overflow-visible">
                    <ArtifactView
                        kind={page.kind}
                        title={page.title}
                        language={page.language}
                        shown={shown}
                        asCode={asCode}
                        pictures={`/pages/${page.id}/pictures/`}
                        lists={{ page: page.id, revision: shown.number, views }}
                        editing={
                            mayManage && shown.number === page.revision
                                ? { page: page.id, revision: page.revision }
                                : undefined
                        }
                        memory={{
                            page: page.id,
                            revision: shown.number,
                            data,
                            canSave: shown.number === page.revision,
                            me: { name: userName ?? '', role: 'member' },
                            writesTo: nano.archived_at ? undefined : nano.name,
                        }}
                        commenting={commenting.view}
                    />
                </div>
                <WentWrong
                    key={page.revision}
                    problems={problemsOf(page, shown.number, artifactProblems)}
                    nanoName={nano.name}
                    onAsk={nano.archived_at ? undefined : ask}
                    onDismiss={() => dismiss(page.id)}
                />
                <CommentsPane
                    state={commenting}
                    revision={shown.number}
                    nanoName={nano.name}
                    handsOver={!nano.archived_at}
                    guestsRead={page.guests_read}
                />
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
                    <Face nano={nano} className="size-8" busy={chat.working} />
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
