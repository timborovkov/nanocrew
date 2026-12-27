import { ChevronRightIcon, ExternalLinkIcon, XIcon } from 'lucide-react';
import { useState } from 'react';

import ChangeCount from '@/components/chat/ChangeCount';
import PullStage from '@/components/chat/PullStage';
import Problem from '@/components/Problem';
import SidePanel from '@/components/SidePanel';
import { Button } from '@/components/ui/button';
import { buttonVariants } from '@/components/ui/button-variants';
import { Skeleton } from '@/components/ui/skeleton';
import { countFiles } from '@/lib/files';
import { changedLinesOf, siteOf } from '@/lib/pulls';
import type { ChangedLine } from '@/lib/pulls';
import { reveal } from '@/lib/reveal';
import type { ChangedFile, PullRequest } from '@/lib/types';
import { useChanges } from '@/lib/use-changes';
import { cn } from '@/lib/utils';

interface Props {
    pull: PullRequest;
    onClose: () => void;
}

/** What a pull request changes, beside the chat. Whatever is too much for that is on the site it's from. */
export default function PullPanel({ pull, onClose }: Props) {
    const { number, address, additions, deletions, files } = pull;
    const title = reveal(pull.title) || `Pull request ${number}`;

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
            <div className="space-y-3 p-4">
                <PullStage pull={pull} />
                <AllChanges pull={pull} />
            </div>
        </SidePanel>
    );
}

function AllChanges({ pull }: { pull: PullRequest }) {
    const { changes, load } = useChanges();
    const site = siteOf(pull.address);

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
            <ul className="space-y-3">
                {changes.files.map((file, index) => (
                    <li key={file.path}>
                        <File file={file} site={site} isFirst={index === 0} />
                    </li>
                ))}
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
    /** Whether it’s the one that’s open until someone folds it. */
    isFirst: boolean;
}

/** One file. Its lines are only drawn once someone opens it. */
function File({ file, site, isFirst }: FileProps) {
    const { path, before, additions, deletions, lines, is_big: isBig, address } = file;
    const [chosen, setChosen] = useState<boolean>();
    const isOpen = chosen ?? isFirst;

    return (
        <details
            open={isOpen}
            onToggle={(event) => setChosen(event.currentTarget.open)}
            className="group/file overflow-hidden rounded-xl border"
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
                        <Lines patch={lines} />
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

const SIGNS: Record<ChangedLine['kind'], string> = {
    added: '+',
    removed: '−',
    same: ' ',
    gap: ' ',
};

const GROUNDS: Record<ChangedLine['kind'], string> = {
    added: 'bg-status-working/10',
    removed: 'bg-destructive/10',
    same: '',
    gap: 'bg-muted text-muted-foreground',
};

/** A stranger may have written them, so they're only ever text. */
function Lines({ patch }: { patch: string }) {
    return (
        <div className="overflow-x-auto">
            <div className="w-max min-w-full py-1.5 font-mono text-label leading-5">
                {changedLinesOf(patch).map(({ at, kind, number, text }) => (
                    <div key={at} className={cn('flex pr-3 whitespace-pre', GROUNDS[kind])}>
                        <span
                            aria-hidden="true"
                            className="w-12 shrink-0 pr-2 text-right text-faint-foreground select-none"
                        >
                            {number ?? '…'}
                        </span>
                        <span className="w-5 shrink-0 text-center select-none">{SIGNS[kind]}</span>
                        <span>{reveal(text)}</span>
                    </div>
                ))}
            </div>
        </div>
    );
}
