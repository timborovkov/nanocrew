import { Head, usePage } from '@inertiajs/react';
import { PrinterIcon } from 'lucide-react';

import ArtifactView from '@/components/artifacts/ArtifactView';
import { Button } from '@/components/ui/button';
import type { Kind, Shown } from '@/lib/artifacts';
import { printArtifact } from '@/lib/frames';
import { useLightPrint } from '@/lib/print';
import { reveal } from '@/lib/reveal';
import { useTheme } from '@/lib/theme';
import { cn } from '@/lib/utils';

interface Props {
    title: string;
    kind: Kind;
    language: string | null;
    blocks: Shown['blocks'];
    source: Shown['source'];
    inlined: Shown['inlined'];
    misses_libraries: boolean;
    can_show: boolean;
    savedAt: string;
}

/** What someone with the link sees. They have no account, so there's nothing here but the page. */
export default function Shared({
    title,
    kind,
    language,
    blocks,
    source,
    inlined,
    misses_libraries,
    can_show,
    savedAt,
}: Props) {
    const { url } = usePage();
    // It scrolls by itself, and may fill whatever room there is...
    const fills = kind === 'html' || kind === 'sheet';

    useTheme();
    useLightPrint();

    return (
        <main className={cn('relative min-h-dvh', fills && 'flex h-dvh flex-col')}>
            <Head title={reveal(title)} />
            <div
                data-scroller
                className={cn(
                    'overflow-x-auto print:overflow-visible',
                    fills && 'flex min-h-0 flex-1 flex-col',
                )}
            >
                <ArtifactView
                    alone
                    kind={kind}
                    title={title}
                    language={language}
                    shown={{
                        blocks,
                        source,
                        inlined,
                        misses_libraries,
                        can_show,
                        saved_at: savedAt,
                    }}
                    pictures={`${url.split(/[?#]/)[0]}/pictures/`}
                />
            </div>
            <footer
                className={cn(
                    'mx-auto flex max-w-3xl items-center justify-between gap-4 px-5 pb-8 text-body-sm text-muted-foreground md:px-8 print:hidden',
                    fills && 'w-full max-w-none border-t py-1 md:px-5',
                )}
            >
                <p>Made with Nanocrew</p>
                <Button variant="ghost" size="sm" onClick={printArtifact}>
                    <PrinterIcon /> Print or save as PDF
                </Button>
            </footer>
        </main>
    );
}
