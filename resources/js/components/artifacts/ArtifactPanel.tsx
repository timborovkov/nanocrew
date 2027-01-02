import { Link, usePage } from '@inertiajs/react';
import { MaximizeIcon, XIcon } from 'lucide-react';
import { useState } from 'react';

import ArtifactBar from '@/components/artifacts/ArtifactBar';
import ArtifactView from '@/components/artifacts/ArtifactView';
import CommentsPane from '@/components/artifacts/CommentsPane';
import OldVersion from '@/components/artifacts/OldVersion';
import WentWrong from '@/components/artifacts/WentWrong';
import Problem from '@/components/Problem';
import SidePanel from '@/components/SidePanel';
import { Button } from '@/components/ui/button';
import { DropdownMenuItem } from '@/components/ui/dropdown-menu';
import { besideChat, fullScreen, listsOf } from '@/lib/artifacts';
import type { Opened } from '@/lib/artifacts';
import type { ArtifactData } from '@/lib/artifact-data';
import { askToFix, dismiss, problemsOf } from '@/lib/artifact-problems';
import { inSpace } from '@/lib/comments';
import type { ArtifactComments } from '@/lib/comments';
import type { ArtifactProblems } from '@/lib/artifact-problems';
import { useArtifactComments, useArtifactData, useListProps } from '@/lib/feed';
import { coversChat } from '@/lib/media';
import { suggest } from '@/lib/message';
import { RECORD_PROPS } from '@/lib/records';
import type { ListView } from '@/lib/records';
import { reveal } from '@/lib/reveal';
import type { Nano, SharedProps } from '@/lib/types';
import { useComments } from '@/lib/use-comments';

const OPENED = ['artifact'];
const NO_LISTS: number[] = [];

interface Props {
    nano: Nano;
    artifact: Opened;
    /** What's in the lists on it, if it's a page. */
    views: ListView[];
    /** What it remembers, if it's HTML. */
    artifactData: ArtifactData | null;
    /** What went wrong in it for whoever is looking, if it's HTML. */
    problems: ArtifactProblems | null;
    /** What people say about it. */
    comments: ArtifactComments | null;
    /** Whether it was open when the page loaded. */
    wasOpen: boolean;
    onClose: () => void;
}

/** What a nano made, beside the chat about it. */
export default function ArtifactPanel(props: Props) {
    const { nano, artifact, views, artifactData, problems, wasOpen, onClose } = props;
    const { page, shown } = artifact;
    const commenting = useComments(inSpace(page.id), useArtifactComments(page.id, props.comments));
    const [asCode, setAsCode] = useState(false);
    const [error, setError] = useState<string>();
    const { url, props: around } = usePage<SharedProps>();
    const chosen = new URLSearchParams(url.split('?')[1]).get('revision');
    const address = (revision?: number) => besideChat(nano.id, page.id, revision);

    const data = useArtifactData(page, artifactData);
    useListProps(OPENED, NO_LISTS, page.id);
    useListProps(RECORD_PROPS, listsOf(views), page.id);

    function ask() {
        // They have to see what they're about to send...
        if (coversChat()) {
            onClose();
        }

        suggest(`/nanos/${nano.id}`, askToFix(page.id));
    }

    return (
        <SidePanel
            wide
            wasOpen={wasOpen}
            label={reveal(page.title)}
            onClose={onClose}
            bar={
                <>
                    <ArtifactBar
                        artifact={artifact}
                        nanoName={nano.name}
                        hasLists={views.length > 0}
                        data={data}
                        heading="h2"
                        asCode={asCode}
                        onAsCode={setAsCode}
                        address={address}
                        onError={setError}
                        comments={commenting}
                        more={
                            <DropdownMenuItem
                                render={
                                    <Link
                                        href={fullScreen(
                                            page.id,
                                            shown.number === page.revision
                                                ? undefined
                                                : shown.number,
                                        )}
                                    />
                                }
                            >
                                <MaximizeIcon /> Full screen
                            </DropdownMenuItem>
                        }
                    />
                    <Button variant="ghost" size="icon" aria-label="Close" onClick={onClose}>
                        <XIcon />
                    </Button>
                </>
            }
        >
            <div className="flex h-full flex-col">
                <Problem text={error} className="border-b px-5 py-3" />
                <OldVersion artifact={artifact} beside newest={address()} onError={setError} />
                <div
                    // Another version starts at the top. A new one that its nano saves doesn't, because someone may be
                    // reading or typing in it...
                    key={`${chosen} ${asCode}`}
                    data-scroller
                    className="min-h-0 flex-1 overflow-auto"
                >
                    <ArtifactView
                        kind={page.kind}
                        title={page.title}
                        language={page.language}
                        shown={shown}
                        asCode={asCode}
                        pictures={`/pages/${page.id}/pictures/`}
                        lists={{ page: page.id, revision: shown.number, views }}
                        editing={
                            artifact.mayManage && shown.number === page.revision
                                ? { page: page.id, revision: page.revision }
                                : undefined
                        }
                        memory={{
                            page: page.id,
                            revision: shown.number,
                            data,
                            canSave: shown.number === page.revision,
                            me: { name: around.userName ?? '', role: 'member' },
                            writesTo: nano.archived_at ? undefined : nano.name,
                        }}
                        commenting={commenting.view}
                    />
                </div>
                <WentWrong
                    key={page.revision}
                    problems={problemsOf(page, shown.number, problems)}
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
        </SidePanel>
    );
}
