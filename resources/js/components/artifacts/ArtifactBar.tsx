import { CheckIcon, CodeXmlIcon, CopyIcon, DownloadIcon, PinIcon, Share2Icon } from 'lucide-react';
import { useState } from 'react';
import type { ReactNode } from 'react';

import VersionsMenu from '@/components/artifacts/VersionsMenu';
import CopyButton from '@/components/chat/CopyButton';
import PageMenu from '@/components/pages/PageMenu';
import { ShareButton, ShareDialog } from '@/components/pages/ShareButton';
import { Button } from '@/components/ui/button';
import { DropdownMenuItem } from '@/components/ui/dropdown-menu';
import { download, fileName, hasPreview, KINDS } from '@/lib/artifacts';
import type { Opened } from '@/lib/artifacts';
import { copyText } from '@/lib/clipboard';
import { reveal } from '@/lib/reveal';

/** On a phone, and beside a chat on a small laptop, there's no room for every button... */
const WITH_ROOM = 'max-sm:hidden lg:max-xl:hidden';
const WITHOUT_ROOM = 'sm:max-lg:hidden xl:hidden';

interface Props {
    artifact: Opened;
    nanoName: string;
    hasLists: boolean;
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
    const { artifact, nanoName, hasLists, heading: Heading, address, onError } = props;
    const { page, shown, versions, mayManage } = artifact;
    const [sharing, setSharing] = useState(false);
    const { source } = shown;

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
            {source !== null && (
                <CopyButton label="Copy" read={() => source} className={WITH_ROOM} />
            )}
            <PageMenu page={page} mayManage={mayManage} onError={onError}>
                {source !== null && (
                    <>
                        <CopyItem read={() => source} />
                        <DropdownMenuItem
                            onClick={() =>
                                download(
                                    fileName(page.title, page.kind, page.language),
                                    page.kind,
                                    source,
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
                {props.more}
            </PageMenu>
            {mayManage && (
                <>
                    <ShareButton
                        page={page}
                        shown={shown.number}
                        nanoName={nanoName}
                        hasLists={hasLists}
                        className={WITH_ROOM}
                    />
                    <ShareDialog
                        page={page}
                        shown={shown.number}
                        nanoName={nanoName}
                        hasLists={hasLists}
                        open={sharing}
                        onOpenChange={setSharing}
                    />
                </>
            )}
        </>
    );
}

/** Stays open for a moment, to say whether it worked. */
function CopyItem({ read }: { read: () => string }) {
    const [result, setResult] = useState<'copied' | 'failed'>();

    async function copy() {
        setResult((await copyText(read())) ? 'copied' : 'failed');
        setTimeout(() => setResult(undefined), 1500);
    }

    return (
        <DropdownMenuItem closeOnClick={false} className={WITHOUT_ROOM} onClick={() => void copy()}>
            {result === 'copied' ? <CheckIcon /> : <CopyIcon />}
            <span role="status">
                {result === 'copied' ? 'Copied' : result === 'failed' ? 'Couldn’t copy' : 'Copy'}
            </span>
        </DropdownMenuItem>
    );
}
