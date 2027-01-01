import { Head, router } from '@inertiajs/react';
import { PrinterIcon } from 'lucide-react';
import { useState } from 'react';

import ArtifactView from '@/components/artifacts/ArtifactView';
import ConfirmButton from '@/components/ConfirmButton';
import Problem from '@/components/Problem';
import { Button } from '@/components/ui/button';
import type { ArtifactData, Me } from '@/lib/artifact-data';
import type { Kind, Shown } from '@/lib/artifacts';
import { printArtifact } from '@/lib/frames';
import { useGuestFeed } from '@/lib/guest-feed';
import type { GuestRole } from '@/lib/guests';
import { useLightPrint } from '@/lib/print';
import { reveal } from '@/lib/reveal';
import { orSay } from '@/lib/saves';
import { useTheme } from '@/lib/theme';
import { useIsOld } from '@/lib/updates';
import { cn } from '@/lib/utils';

interface Props {
    page: { id: number; kind: Kind; language: string | null; title: string };
    shown: Shown;
    guest: Me & { role: GuestRole };
    artifactData: ArtifactData | null;
}

/** An artifact, for someone who joined it without an account. There's nothing else here they could get to. */
export default function Show({ page, shown, guest, artifactData }: Props) {
    const address = `/guest/${page.id}`;
    const isOld = useIsOld();
    const [error, setError] = useState<string>();
    // Only HTML has something to use, and not only to read...
    const isApp = page.kind === 'html';
    // It scrolls by itself, and may fill whatever room there is...
    const fills = isApp || page.kind === 'sheet';

    useGuestFeed(address);
    useTheme();
    useLightPrint();

    return (
        <main className={cn('relative min-h-dvh', fills && 'flex h-dvh flex-col')}>
            <Head title={reveal(page.title)} />
            {isOld && (
                <div
                    role="status"
                    className="flex items-center justify-center gap-3 border-b bg-card px-4 py-2 text-body-sm print:hidden"
                >
                    <p>
                        There’s a new version of Nanocrew. Until you load it, nothing new shows up.
                    </p>
                    <Button variant="secondary" size="sm" onClick={() => window.location.reload()}>
                        Load it
                    </Button>
                </div>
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
                    memory={{
                        page: page.id,
                        revision: shown.number,
                        data: artifactData ?? undefined,
                        canSave: guest.role !== 'viewer',
                        me: guest,
                    }}
                />
            </div>
            <Problem text={error} className="border-t px-5 py-2 print:hidden" />
            <footer
                className={cn(
                    'mx-auto flex max-w-3xl flex-wrap items-center gap-x-4 gap-y-1 px-5 pb-8 text-body-sm text-muted-foreground md:px-8 print:hidden',
                    fills && 'w-full max-w-none border-t py-1 md:px-5',
                )}
            >
                <p className="min-w-0 flex-1 break-words">
                    You’re here as {reveal(guest.name)}
                    {isApp && guest.role === 'viewer' && ', and can only look'}
                </p>
                <Button variant="ghost" size="sm" onClick={printArtifact}>
                    <PrinterIcon /> Print
                </Button>
                <ConfirmButton
                    label="Leave"
                    title="Leave this?"
                    action="Leave"
                    variant="outline"
                    size="sm"
                    onConfirm={() => router.delete(address, { ...orSay(setError) })}
                >
                    This browser can’t open it any more
                    {isApp && ', and what it saved only for you is deleted'}. To come back, you need
                    a link that still works.
                </ConfirmButton>
            </footer>
        </main>
    );
}
