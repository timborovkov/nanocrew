import { Link, usePage } from '@inertiajs/react';
import { ExternalLinkIcon } from 'lucide-react';

import ChangeCount from '@/components/chat/ChangeCount';
import ChatCard from '@/components/chat/ChatCard';
import PullStage from '@/components/chat/PullStage';
import { buttonVariants } from '@/components/ui/button-variants';
import { BESIDE, besideAddress } from '@/lib/beside';
import { countFiles } from '@/lib/files';
import { siteOf } from '@/lib/pulls';
import { reveal } from '@/lib/reveal';
import type { PullRequest } from '@/lib/types';

/** A pull request that was opened in this chat. It stays up to date by itself. */
export default function PullCard({ pull }: { pull: PullRequest }) {
    const { url, props } = usePage<{ pull?: PullRequest | null }>();
    const { number, address, state, additions, deletions, files, on_github: onGitHub } = pull;
    const isOpen = props.pull?.id === pull.id;
    const isKnown = state !== null;

    return (
        <ChatCard
            label={`Pull request ${number}`}
            title={reveal(pull.title) || `Pull request ${number}`}
            actions={
                <>
                    {isKnown && (
                        <Link
                            href={besideAddress(url, isOpen ? undefined : { pull: pull.id })}
                            {...BESIDE}
                            className={buttonVariants({ variant: 'secondary' })}
                        >
                            {isOpen ? 'Hide changes' : 'See changes'}
                        </Link>
                    )}
                    <a
                        href={address}
                        target="_blank"
                        rel="noreferrer"
                        className={buttonVariants({ variant: isKnown ? 'ghost' : 'secondary' })}
                    >
                        Open on {siteOf(address)}
                        <ExternalLinkIcon />
                    </a>
                </>
            }
        >
            <p>
                {reveal(pull.repository)} #{number}
                {isKnown && (
                    <>
                        {' · '}
                        {countFiles(files)},{' '}
                        <ChangeCount additions={additions} deletions={deletions} />
                    </>
                )}
            </p>
            {!isKnown && onGitHub && (
                <p>
                    Nanocrew can’t see how it stands yet. For a private repository, connect GitHub
                    in Settings, under Apps.
                </p>
            )}
            <div className="mt-2 empty:hidden">
                <PullStage pull={pull} />
            </div>
        </ChatCard>
    );
}
