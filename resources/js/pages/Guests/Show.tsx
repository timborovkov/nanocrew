import { Head } from '@inertiajs/react';
import { useState } from 'react';

import ArtifactView from '@/components/artifacts/ArtifactView';
import CommentsPane from '@/components/artifacts/CommentsPane';
import GuestBar from '@/components/guests/GuestBar';
import GuestChatPanel from '@/components/guests/GuestChatPanel';
import GuestVersion from '@/components/guests/GuestVersion';
import Problem from '@/components/Problem';
import { Button } from '@/components/ui/button';
import type { ArtifactData, Me, Memory } from '@/lib/artifact-data';
import type { Kind, Shown } from '@/lib/artifacts';
import { asGuest } from '@/lib/comments';
import type { ArtifactComments } from '@/lib/comments';
import { hasChat } from '@/lib/guest-chat';
import type { GuestChat } from '@/lib/guest-chat';
import { useGuestFeed } from '@/lib/guest-feed';
import { mayEdit } from '@/lib/guests';
import type { GuestRole, Managed } from '@/lib/guests';
import type { Version } from '@/lib/pages';
import { useLightPrint } from '@/lib/print';
import { useOwnApp } from '@/lib/own-app';
import type { AppCard } from '@/lib/own-app';
import { reveal } from '@/lib/reveal';
import type { Editing } from '@/lib/sheets';
import { useTheme } from '@/lib/theme';
import { useIsOld } from '@/lib/updates';
import { useComments } from '@/lib/use-comments';
import { cn } from '@/lib/utils';

interface Props {
    app: AppCard;
    page: { id: number; kind: Kind; language: string | null; title: string };
    /** Only an editor hears which version it is. */
    shown: Omit<Shown, 'number'> & { number?: number };
    /** Those an editor can go back to, the newest first. */
    versions: Version[] | null;
    guest: Me & { role: GuestRole };
    /** Nothing for someone who can only look. */
    guestChat?: GuestChat | null;
    artifactData: ArtifactData | null;
    artifactComments: ArtifactComments | null;
    /** Only for someone who decides about the other guests. */
    managed: Managed | null;
}

/** An artifact, for someone who joined it without an account. There's nothing else here they could get to. */
export default function Show(props: Props) {
    const { app, page, shown, versions, guest, guestChat, artifactComments, managed } = props;
    const address = `/guest/${page.id}`;
    const home = `${address}/app`;
    const [error, setError] = useState<string>();
    // Only HTML has something to use, and not only to read...
    const isApp = page.kind === 'html';
    // It scrolls by itself, and may fill whatever room there is...
    const fills = isApp || page.kind === 'sheet';
    const newest = versions?.[0]?.number;
    const chat = hasChat(guestChat) ? guestChat : undefined;
    const [isChatting, setIsChatting] = useState(false);

    const commenting = useComments(asGuest(page.id), artifactComments, guest.role === 'viewer');

    useGuestFeed(address);
    useOwnApp(address, app);
    useTheme();
    useLightPrint();

    return (
        <div className={cn('lg:flex', isChatting && 'lg:h-dvh lg:overflow-hidden')}>
            <main
                className={cn(
                    'relative min-h-dvh min-w-0 flex-1',
                    fills && 'flex h-dvh flex-col',
                    isChatting && 'lg:min-h-0 lg:overflow-y-auto',
                )}
            >
                <Head title={reveal(page.title)} />
                <NewApp />
                {newest !== undefined && (
                    <GuestVersion
                        address={address}
                        home={home}
                        shown={shown.number}
                        newest={newest}
                        onError={setError}
                    />
                )}
                <div
                    data-scroller
                    className={cn(
                        'overflow-x-auto print:overflow-visible',
                        fills && 'flex min-h-0 flex-1 flex-col',
                    )}
                >
                    <ArtifactView
                        alone
                        kind={page.kind}
                        title={page.title}
                        language={page.language}
                        shown={shown}
                        pictures={`${address}/pictures/`}
                        editing={editingOf(props)}
                        memory={{ ...memoryOf(props), onSent: () => setIsChatting(true) }}
                        commenting={commenting.view}
                    />
                </div>
                <Problem text={error} className="border-t px-5 py-2 print:hidden" />
                <CommentsPane
                    state={commenting}
                    revision={shown.number}
                    nanoName={chat ? reveal(chat.nano) : ''}
                    handsOver={chat?.why_not === null && mayEdit(guest.role)}
                    className="sticky bottom-0 z-10 max-h-[50dvh]"
                />
                <GuestBar
                    page={page}
                    app={app}
                    home={home}
                    role={guest.role}
                    name={guest.name}
                    versions={versions}
                    shown={shown.number}
                    chat={chat}
                    comments={commenting}
                    managed={managed}
                    isChatting={isChatting}
                    onChat={() => setIsChatting((isOpen) => !isOpen)}
                    onError={setError}
                />
            </main>
            {chat && (
                <GuestChatPanel
                    page={page.id}
                    chat={chat}
                    isOpen={isChatting}
                    onClose={() => setIsChatting(false)}
                />
            )}
        </div>
    );
}

/** Where an editor saves the cells of the newest version. */
function editingOf({ page, shown, versions, guest }: Props): Editing | undefined {
    const newest = versions?.[0]?.number;

    return mayEdit(guest.role) && newest !== undefined && newest === shown.number
        ? { page: page.id, revision: newest, address: `/guest/${page.id}/sheet` }
        : undefined;
}

/** What the artifact gets to work with. Only an editor ever sees one that isn't the newest. */
function memoryOf({ page, shown, versions, guest, guestChat, artifactData }: Props): Memory {
    const mayWrite = guestChat?.why_not === null || guestChat?.why_not === 'busy';

    return {
        page: page.id,
        data: artifactData ?? undefined,
        canSave: guest.role !== 'viewer' && shown.number === versions?.[0]?.number,
        me: guest,
        writesTo: mayWrite ? guestChat?.nano : undefined,
    };
}

/** Says that this page is older than the server by now. */
function NewApp() {
    const isOld = useIsOld();

    if (!isOld) {
        return null;
    }

    return (
        <div
            role="status"
            className="flex items-center justify-center gap-3 border-b bg-card px-4 py-2 text-body-sm print:hidden"
        >
            <p>There’s a new version of Nanocrew. Until you load it, nothing new shows up.</p>
            <Button variant="secondary" size="sm" onClick={() => window.location.reload()}>
                Load it
            </Button>
        </div>
    );
}
