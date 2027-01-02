import { ChevronRightIcon, ExternalLinkIcon, XIcon } from 'lucide-react';
import { useEffect, useEffectEvent, useRef, useState } from 'react';

import CommentsButton from '@/components/artifacts/CommentsButton';
import ChangeCount from '@/components/chat/ChangeCount';
import ChangedLines from '@/components/chat/ChangedLines';
import type { LineComments } from '@/components/chat/ChangedLines';
import PullComments from '@/components/chat/PullComments';
import PullStage from '@/components/chat/PullStage';
import Problem from '@/components/Problem';
import SidePanel from '@/components/SidePanel';
import { Button } from '@/components/ui/button';
import { buttonVariants } from '@/components/ui/button-variants';
import { Skeleton } from '@/components/ui/skeleton';
import { countFiles } from '@/lib/files';
import { coversChat } from '@/lib/media';
import { linesAt } from '@/lib/pull-comments';
import { siteOf } from '@/lib/pulls';
import { reveal } from '@/lib/reveal';
import { say } from '@/lib/toasts';
import type { ChangedFile, Nano, PullRequest } from '@/lib/types';
import { useChanges } from '@/lib/use-changes';
import { usePullComments } from '@/lib/use-pull-comments';
import type { PullCommentsState } from '@/lib/use-pull-comments';

export type PullNano = Pick<Nano, 'name'> & Partial<Pick<Nano, 'archived_at'>>;

interface Props {
    pull: PullRequest;
    /** Who gets comments on it. */
    nano?: PullNano;
    /** The group it's open in, if it isn't the nano's own chat. */
    group?: number;
    onClose: () => void;
}

/** What a pull request changes, beside the chat. Whatever is too much for that is on the site it's from. */
export default function PullPanel({ pull, nano: shower, group, onClose }: Props) {
    // One in the archive can't do anything about them...
    const nano = shower?.archived_at ? undefined : shower;
    const { number, address, additions, deletions, files } = pull;
    const title = reveal(pull.title) || `Pull request ${number}`;
    const { changes, load } = useChanges();
    const commenting = usePullComments({
        pull,
        group,
        changes,
        onSent: () => {
            // Beside it, the chat shows it already...
            if (coversChat()) {
                say({ text: `Sent to ${nano?.name}` });
            }
        },
    });
    const isLoaded = typeof changes === 'object' && changes.kind === 'files';

    function reload() {
        commenting.onSeen();
        load();
    }

    return (
        <SidePanel
            wide
            label={title}
            onClose={onClose}
            bar={
                <>
                    <div className="min-w-0 flex-1">
                        <h2 className="truncate text-body font-medium">{title}</h2>
                        <p className="truncate text-label text-muted-foreground">
                            {reveal(pull.repository)} #{number} · {countFiles(files)},{' '}
                            <ChangeCount additions={additions} deletions={deletions} />
                        </p>
                    </div>
                    {nano && (isLoaded || commenting.comments.length > 0) && (
                        <CommentsButton
                            count={commenting.comments.length}
                            kind="not sent"
                            isOpen={commenting.isOpen}
                            onOpen={commenting.onOpen}
                        />
                    )}
                    <a
                        href={address}
                        target="_blank"
                        rel="noreferrer"
                        aria-label={`Open on ${siteOf(address)}`}
                        className={buttonVariants({ variant: 'ghost' })}
                    >
                        <span className="max-sm:hidden">Open on {siteOf(address)}</span>
                        <ExternalLinkIcon />
                    </a>
                    <Button variant="ghost" size="icon" aria-label="Close" onClick={onClose}>
                        <XIcon />
                    </Button>
                </>
            }
        >
            <div className="flex h-full flex-col">
                <div data-scroller className="min-h-0 flex-1 space-y-3 overflow-y-auto p-4">
                    <PullStage pull={pull} />
                    <AllChanges
                        pull={pull}
                        changes={changes}
                        load={reload}
                        commenting={nano && commenting}
                    />
                </div>
                {nano && (
                    <PullComments
                        state={commenting}
                        nanoName={nano.name}
                        isLoaded={isLoaded}
                        onReload={reload}
                    />
                )}
            </div>
        </SidePanel>
    );
}

interface AllChangesProps extends ReturnType<typeof useChanges> {
    pull: PullRequest;
    commenting?: PullCommentsState;
}

function AllChanges({ pull, changes, load, commenting }: AllChangesProps) {
    const site = siteOf(pull.address);
    const home = useRef<HTMLUListElement>(null);
    /** What they opened or folded themselves. */
    const [chosen, setChosen] = useState<Record<string, boolean>>({});
    const comments = commenting?.comments ?? [];
    const { wanted } = commenting ?? {};
    const [shown, setShown] = useState(wanted);
    const target = comments.find(({ key }) => key === wanted?.key)?.about?.path;

    // Its lines are only there once the file is open...
    if (wanted !== shown) {
        setShown(wanted);

        if (target !== undefined) {
            setChosen({ ...chosen, [target]: true });
        }
    }

    const goThere = useEffectEvent(() => {
        home.current
            ?.querySelector(`[data-comment="${wanted?.key}"]`)
            ?.scrollIntoView({ block: 'center', behavior: 'smooth' });
    });

    useEffect(() => {
        if (shown) {
            goThere();
        }
    }, [shown]);

    if (changes === undefined) {
        return (
            <div role="status" className="space-y-3">
                <span className="sr-only">Loading the changes</span>
                {Array.from({ length: Math.min(Math.max(pull.files, 1), 8) }, (_, index) => (
                    <Skeleton key={index} className="h-11 rounded-xl" />
                ))}
            </div>
        );
    }

    if (changes === 'failed' || changes.kind === 'trouble') {
        return (
            <div className="space-y-3">
                <Problem
                    text={changes === 'failed' ? 'The changes didn’t load.' : changes.problem}
                />
                <Button variant="secondary" onClick={load}>
                    Try again
                </Button>
            </div>
        );
    }

    if (changes.kind === 'too_big') {
        return (
            <p className="text-body text-muted-foreground">
                This changes too much to show here.{' '}
                <SiteLink address={`${pull.address}/files`}>See it on {site}</SiteLink>
            </p>
        );
    }

    return (
        <>
            {changes.head !== pull.head && (
                <div
                    role="status"
                    className="flex flex-wrap items-center gap-3 text-body-sm text-muted-foreground"
                >
                    It has changed since.
                    <Button variant="secondary" size="sm" onClick={load}>
                        Show the new changes
                    </Button>
                </div>
            )}
            <ul ref={home} className="space-y-3">
                {changes.files.map((file, index) => {
                    const own = comments.filter(({ about }) => about?.path === file.path);
                    const { head } = changes;
                    const { about, rows } = commenting?.current ?? {};

                    return (
                        <li key={file.path}>
                            <File
                                file={file}
                                site={site}
                                isOpen={chosen[file.path] ?? (index === 0 || own.length > 0)}
                                onToggle={(isOpen) =>
                                    setChosen((all) => ({ ...all, [file.path]: isOpen }))
                                }
                                commenting={
                                    commenting && head
                                        ? {
                                              comments: own,
                                              active: about?.path === file.path ? rows : undefined,
                                              onPick: (lines, picked, focuses) =>
                                                  commenting.onPick(
                                                      linesAt(file.path, head, lines, picked),
                                                      focuses,
                                                  ),
                                              onOpen: () => commenting.onOpen(true),
                                          }
                                        : undefined
                                }
                            />
                        </li>
                    );
                })}
            </ul>
            {changes.files.length === 0 && (
                <p className="text-body text-muted-foreground">It changes no files.</p>
            )}
            {changes.left_out > 0 && (
                <p className="text-body-sm text-muted-foreground">
                    {countFiles(changes.left_out)} more{' '}
                    <SiteLink address={`${pull.address}/files`}>on {site}</SiteLink>
                </p>
            )}
        </>
    );
}

function SiteLink({ address, children }: { address: string; children: React.ReactNode }) {
    return (
        <a
            href={address}
            target="_blank"
            rel="noreferrer"
            className="rounded-sm text-link underline underline-offset-3 outline-none hover:decoration-2 focus-visible:ring-2 focus-visible:ring-ring"
        >
            {children}
        </a>
    );
}

interface FileProps {
    file: ChangedFile;
    site: string;
    isOpen: boolean;
    onToggle: (isOpen: boolean) => void;
    commenting?: LineComments;
}

/** One file. Its lines are only drawn once someone opens it. */
function File({ file, site, isOpen, onToggle, commenting }: FileProps) {
    const { path, before, additions, deletions, lines, is_big: isBig, address } = file;

    return (
        <details
            open={isOpen}
            onToggle={(event) => onToggle(event.currentTarget.open)}
            // Hiding what's too much would keep what sticks inside from doing so...
            className="group/file overflow-clip rounded-xl border"
        >
            <summary className="flex cursor-pointer list-none items-center gap-2 bg-card px-3 py-2.5 outline-none focus-visible:inset-ring-2 focus-visible:inset-ring-ring [&::-webkit-details-marker]:hidden">
                <ChevronRightIcon
                    aria-hidden="true"
                    className="size-3.5 shrink-0 text-muted-foreground group-open/file:rotate-90"
                />
                <span className="min-w-0 flex-1 font-mono text-label wrap-anywhere">
                    {before && `${reveal(before)} → `}
                    {reveal(path)}
                </span>
                {additions + deletions > 0 && (
                    <span className="shrink-0 text-label">
                        <ChangeCount additions={additions} deletions={deletions} />
                    </span>
                )}
            </summary>
            {isOpen && (
                <div className="border-t">
                    {lines === null ? (
                        <p className="px-3 py-2.5 text-body-sm text-muted-foreground">
                            {isBig ? 'Too much to show here. ' : `${whyNone(file)} `}
                            <SiteLink address={address}>See it on {site}</SiteLink>
                        </p>
                    ) : (
                        <ChangedLines path={path} patch={lines} commenting={commenting} />
                    )}
                </div>
            )}
        </details>
    );
}

/** Why a file has no changed lines, where that isn't because there are too many. */
function whyNone({ status }: ChangedFile): string {
    switch (status) {
        case 'renamed':
            return 'Only its name changed.';
        case 'removed':
            return 'This file was deleted.';
        default:
            return 'This file has no text to show.';
    }
}
