import {
    CodeXmlIcon,
    DatabaseIcon,
    DownloadIcon,
    PinIcon,
    Share2Icon,
    UsersIcon,
} from 'lucide-react';
import { useState } from 'react';
import type { ReactNode } from 'react';

import SavedDataDialog from '@/components/artifacts/SavedDataDialog';
import VersionsMenu from '@/components/artifacts/VersionsMenu';
import CopyButton from '@/components/chat/CopyButton';
import CopyItem from '@/components/chat/CopyItem';
import PageMenu from '@/components/pages/PageMenu';
import { ShareButton, ShareDialog } from '@/components/pages/ShareDialog';
import { Button } from '@/components/ui/button';
import { DropdownMenuItem } from '@/components/ui/dropdown-menu';
import type { ArtifactData } from '@/lib/artifact-data';
import { alone, download, fileName, hasPreview, KINDS, withPictures } from '@/lib/artifacts';
import type { Opened } from '@/lib/artifacts';
import { useGuestProps } from '@/lib/feed';
import { reveal } from '@/lib/reveal';

/** On a phone, and beside a chat on a small laptop, there's no room for every button... */
const WITH_ROOM = 'max-sm:hidden lg:max-xl:hidden';
const WITHOUT_ROOM = 'sm:max-lg:hidden xl:hidden';

interface Props {
    artifact: Opened;
    nanoName: string;
    hasLists: boolean;
    /** What it remembers, if it's HTML. */
    data?: ArtifactData;
    /** Which heading the title is on this screen. */
    heading: 'h1' | 'h2' | 'p';
    asCode: boolean;
    onAsCode: (asCode: boolean) => void;
    /** Where a version of it is, or the newest one. */
    address: (revision?: number) => string;
    onError: (problem?: string) => void;
    /** More things for its menu. */
    more?: ReactNode;
    /** More buttons, between those that change what's shown and those about the whole thing. */
    children?: ReactNode;
}

/** What an artifact is called, and all that can be done with it. */
export default function ArtifactBar(props: Props) {
    const { artifact, nanoName, hasLists, data, heading: Heading, address, onError } = props;
    const { page, shown, versions, mayManage } = artifact;
    const [sharing, setSharing] = useState(false);
    const [showsData, setShowsData] = useState(false);
    const { source } = shown;
    useGuestProps(page.id);

    const whole = () => withPictures(source ?? '', shown.inlined);

    return (
        <>
            <div className="min-w-0 flex-1">
                <Heading className="flex items-center gap-1.5 text-body font-medium">
                    <span className="truncate">{reveal(page.title)}</span>
                    {page.pinned && (
                        <PinIcon
                            role="img"
                            aria-label="Pinned"
                            className="size-3.5 shrink-0 text-muted-foreground"
                        />
                    )}
                    {page.has_guests && (
                        <UsersIcon
                            role="img"
                            aria-label="Guests can open it"
                            className="size-3.5 shrink-0 text-muted-foreground"
                        />
                    )}
                </Heading>
                <p className="flex gap-1 text-label whitespace-nowrap text-muted-foreground">
                    {KINDS[page.kind]}
                    <span aria-hidden="true">·</span>
                    <VersionsMenu
                        versions={versions}
                        shown={shown.number}
                        newest={page.revision}
                        address={address}
                    />
                </p>
            </div>
            {props.asCode && (
                <Button variant="secondary" size="sm" onClick={() => props.onAsCode(false)}>
                    Preview
                </Button>
            )}
            {props.children}
            {source !== null && <CopyButton label="Copy" read={whole} className={WITH_ROOM} />}
            <PageMenu page={page} mayManage={mayManage} onError={onError}>
                {source !== null && (
                    <>
                        <CopyItem read={whole} className={WITHOUT_ROOM} />
                        <DropdownMenuItem
                            onClick={() =>
                                download(
                                    fileName(page.title, page.kind, page.language),
                                    page.kind === 'html' ? alone(whole()) : whole(),
                                )
                            }
                        >
                            <DownloadIcon /> Download
                        </DropdownMenuItem>
                    </>
                )}
                {mayManage && (
                    <DropdownMenuItem className={WITHOUT_ROOM} onClick={() => setSharing(true)}>
                        <Share2Icon /> Share
                    </DropdownMenuItem>
                )}
                {source !== null && hasPreview(page.kind) && !props.asCode && (
                    <DropdownMenuItem onClick={() => props.onAsCode(true)}>
                        <CodeXmlIcon />{' '}
                        {page.kind === 'document' ? 'Show the text' : 'Show the code'}
                    </DropdownMenuItem>
                )}
                {data && (
                    <DropdownMenuItem onClick={() => setShowsData(true)}>
                        <DatabaseIcon /> Saved data
                    </DropdownMenuItem>
                )}
                {props.more}
            </PageMenu>
            {data && (
                <SavedDataDialog
                    data={data}
                    mayManage={mayManage}
                    open={showsData}
                    onOpenChange={setShowsData}
                />
            )}
            {mayManage && (
                <>
                    <ShareButton
                        page={page}
                        className={WITH_ROOM}
                        onClick={() => setSharing(true)}
                    />
                    <ShareDialog
                        page={page}
                        shown={shown.number}
                        nanoName={nanoName}
                        hasLists={hasLists}
                        remembers={data !== undefined}
                        open={sharing}
                        onOpenChange={setSharing}
                    />
                </>
            )}
        </>
    );
}
