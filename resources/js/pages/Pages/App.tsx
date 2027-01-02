import { Head, Link, router, usePage } from '@inertiajs/react';
import {
    ChevronLeftIcon,
    EllipsisIcon,
    MessageCircleIcon,
    PinIcon,
    PinOffIcon,
    PrinterIcon,
    SmartphoneIcon,
} from 'lucide-react';
import { useState } from 'react';

import ArtifactView from '@/components/artifacts/ArtifactView';
import WentWrong from '@/components/artifacts/WentWrong';
import AddAppDialog from '@/components/install/AddAppDialog';
import Problem from '@/components/Problem';
import { Button } from '@/components/ui/button';
import { buttonVariants } from '@/components/ui/button-variants';
import {
    DropdownMenu,
    DropdownMenuContent,
    DropdownMenuItem,
    DropdownMenuSeparator,
    DropdownMenuTrigger,
} from '@/components/ui/dropdown-menu';
import type { ArtifactData } from '@/lib/artifact-data';
import { askToFix, dismiss, problemsOf } from '@/lib/artifact-problems';
import type { ArtifactProblems } from '@/lib/artifact-problems';
import { besideChat, listsOf, onItsOwn } from '@/lib/artifacts';
import type { Opened } from '@/lib/artifacts';
import { useArtifactData, useListProps } from '@/lib/feed';
import { printArtifact } from '@/lib/frames';
import { addLabel } from '@/lib/install';
import { suggest } from '@/lib/message';
import { useOwnApp, useOwnWindow } from '@/lib/own-app';
import type { AppCard } from '@/lib/own-app';
import { togglePagePin } from '@/lib/page-pins';
import { RECORD_PROPS } from '@/lib/records';
import type { ListView } from '@/lib/records';
import { reveal } from '@/lib/reveal';
import { say } from '@/lib/toasts';
import type { Nano, SharedProps } from '@/lib/types';

interface Props extends Omit<Opened, 'versions'> {
    app: AppCard;
    /** What's in the lists on it, by block. */
    views: ListView[];
    /** What it remembers, if it's HTML. */
    artifactData: ArtifactData | null;
    /** What went wrong in it for whoever is looking, if it's HTML. */
    artifactProblems: ArtifactProblems | null;
    nano: Nano;
}

/** An artifact that someone uses like any other app: nothing else is on the screen but one bar of ours. */
export default function App(props: Props) {
    const { app, page, shown, mayManage, views, artifactData, artifactProblems, nano } = props;
    const { userName } = usePage<SharedProps>().props;
    const [isAdding, setIsAdding] = useState(false);
    const [error, setError] = useState<string>();
    const base = `/pages/${page.id}`;
    const isOwn = useOwnWindow(base);
    const chat = besideChat(`/nanos/${nano.id}`, page.id);

    useOwnApp(base, app);
    const data = useArtifactData(page, artifactData);
    useListProps(RECORD_PROPS, listsOf(views), page.id);

    function ask() {
        suggest(`/nanos/${nano.id}`, askToFix(page.id));
        router.visit(chat);
    }

    return (
        <div className="flex min-w-0 flex-1 flex-col print:block">
            <Head title={reveal(page.title)} />
            <header className="app-bar flex shrink-0 items-center gap-1 border-b px-3 print:hidden">
                {/* There's nothing to go back to in a window that only has this... */}
                {!isOwn && (
                    <Link
                        href={chat}
                        aria-label={`Back to ${nano.name}`}
                        className={buttonVariants({ variant: 'ghost', size: 'icon' })}
                    >
                        <ChevronLeftIcon />
                    </Link>
                )}
                {/* A page has its title on it too, and that one counts... */}
                <Title is={page.kind === 'page' ? 'p' : 'h1'} text={reveal(page.title)} />
                <DropdownMenu>
                    <DropdownMenuTrigger
                        render={
                            <Button
                                variant="ghost"
                                size="icon"
                                aria-label={`More for ${reveal(page.title)}`}
                                className="text-muted-foreground"
                            />
                        }
                    >
                        <EllipsisIcon />
                    </DropdownMenuTrigger>
                    <DropdownMenuContent align="end" className="w-56">
                        <DropdownMenuItem onClick={() => togglePagePin(page, setError)}>
                            {page.pinned ? <PinOffIcon /> : <PinIcon />}
                            {page.pinned ? 'Unpin' : 'Pin'}
                        </DropdownMenuItem>
                        {!isOwn && (
                            <DropdownMenuItem onClick={() => setIsAdding(true)}>
                                <SmartphoneIcon /> {addLabel()}
                            </DropdownMenuItem>
                        )}
                        <DropdownMenuItem onClick={printArtifact}>
                            <PrinterIcon /> Print
                        </DropdownMenuItem>
                        <DropdownMenuSeparator />
                        <DropdownMenuItem render={<Link href={chat} />}>
                            <MessageCircleIcon /> Open beside the chat
                        </DropdownMenuItem>
                    </DropdownMenuContent>
                </DropdownMenu>
            </header>
            <AddAppDialog
                app={{ name: app.name, path: onItsOwn(page.id), isGuest: false }}
                icon={app.icon}
                open={isAdding}
                onOpenChange={setIsAdding}
            />
            <Problem text={error} className="border-b px-5 py-3 print:hidden" />
            <div data-scroller className="min-h-0 flex-1 overflow-auto print:overflow-visible">
                <ArtifactView
                    kind={page.kind}
                    title={page.title}
                    language={page.language}
                    shown={shown}
                    pictures={`${base}/pictures/`}
                    lists={{ page: page.id, revision: shown.number, views }}
                    editing={mayManage ? { page: page.id, revision: page.revision } : undefined}
                    memory={{
                        page: page.id,
                        revision: shown.number,
                        data,
                        canSave: true,
                        me: { name: userName ?? '', role: 'member' },
                        writesTo: nano.archived_at ? undefined : nano.name,
                        // The chat isn't here to show it...
                        onSent: () =>
                            say({
                                text: `Sent to ${nano.name}.`,
                                offer: { label: 'Open chat', onTake: () => router.visit(chat) },
                            }),
                    }}
                />
            </div>
            <WentWrong
                key={page.revision}
                problems={problemsOf(page, shown.number, artifactProblems)}
                nanoName={nano.name}
                onAsk={nano.archived_at ? undefined : ask}
                onDismiss={() => dismiss(page.id)}
            />
        </div>
    );
}

function Title({ is: Heading, text }: { is: 'h1' | 'p'; text: string }) {
    return <Heading className="min-w-0 flex-1 truncate px-2 text-body font-medium">{text}</Heading>;
}
