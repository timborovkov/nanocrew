import { router } from '@inertiajs/react';
import { MessageCircleIcon, PrinterIcon, SmartphoneIcon } from 'lucide-react';
import { useState } from 'react';

import CommentsButton from '@/components/artifacts/CommentsButton';
import VersionsMenu from '@/components/artifacts/VersionsMenu';
import ConfirmButton from '@/components/ConfirmButton';
import ManageGuests from '@/components/guests/ManageGuests';
import AddAppDialog from '@/components/install/AddAppDialog';
import { Button } from '@/components/ui/button';
import type { Kind } from '@/lib/artifacts';
import type { GuestChat } from '@/lib/guest-chat';
import type { GuestRole, Managed } from '@/lib/guests';
import type { Version } from '@/lib/pages';
import { printArtifact } from '@/lib/frames';
import { addLabel, isInstalled } from '@/lib/install';
import type { AppCard } from '@/lib/own-app';
import { reveal } from '@/lib/reveal';
import { orSay } from '@/lib/saves';
import type { CommentsState } from '@/lib/use-comments';
import { cn } from '@/lib/utils';

interface Props {
    page: { id: number; kind: Kind };
    app: AppCard;
    /** Where they see the newest version. */
    home: string;
    name: string;
    role: GuestRole;
    /** Only for an editor, and so is the number of the one that's shown. */
    versions: Version[] | null;
    shown?: number;
    /** Nothing where they can't write to anyone. */
    chat?: GuestChat;
    comments: CommentsState;
    /** Only for someone who decides about the other guests. */
    managed: Managed | null;
    isChatting: boolean;
    onChat: () => void;
    onError: (problem: string) => void;
}

/** Under an artifact: who a guest is here, and what else they can do. */
export default function GuestBar(props: Props) {
    const { page, name, role, versions, shown, chat, isChatting, onChat, onError } = props;
    const { comments, managed, app, home } = props;
    const [isAdding, setIsAdding] = useState(false);
    const address = `/guest/${page.id}`;
    const isApp = page.kind === 'html';
    const fills = isApp || page.kind === 'sheet';

    return (
        <footer
            className={cn(
                'mx-auto flex max-w-3xl flex-wrap items-center gap-x-4 gap-y-1 px-5 pb-8 text-body-sm text-muted-foreground md:px-8 print:hidden',
                fills && 'w-full max-w-none border-t py-1 md:px-5',
            )}
        >
            <p className="min-w-0 grow basis-full break-words sm:basis-0">
                You’re here as {reveal(name)}
                {isApp && role === 'viewer' && ', and can only look'}
            </p>
            {versions && versions.length > 1 && shown !== undefined && (
                <VersionsMenu
                    versions={versions}
                    shown={shown}
                    newest={versions[0]?.number ?? shown}
                    address={(revision) => (revision ? `${home}?revision=${revision}` : home)}
                />
            )}
            <CommentsButton
                count={comments.open}
                kind="open"
                isOpen={comments.isOpen}
                onOpen={comments.onOpen}
            />
            {managed && (
                <ManageGuests
                    page={page.id}
                    isApp={isApp}
                    nanoName={chat ? reveal(chat.nano) : 'the nano'}
                    managed={managed}
                />
            )}
            {chat && (
                <Button variant="secondary" size="sm" aria-expanded={isChatting} onClick={onChat}>
                    <MessageCircleIcon /> Write to {reveal(chat.nano)}
                </Button>
            )}
            {!isInstalled() && (
                <Button variant="ghost" size="sm" onClick={() => setIsAdding(true)}>
                    <SmartphoneIcon /> {addLabel()}
                </Button>
            )}
            <AddAppDialog
                app={{ name: app.name, path: home, isGuest: true }}
                icon={app.icon}
                open={isAdding}
                onOpenChange={setIsAdding}
            />
            <Button variant="ghost" size="sm" onClick={printArtifact}>
                <PrinterIcon /> Print
            </Button>
            <ConfirmButton
                label="Leave"
                title="Leave this?"
                action="Leave"
                variant="outline"
                size="sm"
                onConfirm={() => router.delete(address, { ...orSay(onError) })}
            >
                This browser can’t open it any more
                {isApp && ', and what it saved only for you is deleted'}
                {chat && ', with what you wrote'}. To come back, you need a link that still works.
            </ConfirmButton>
        </footer>
    );
}
