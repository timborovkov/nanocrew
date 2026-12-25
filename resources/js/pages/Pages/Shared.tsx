import { Head, usePage } from '@inertiajs/react';
import { PrinterIcon } from 'lucide-react';

import ArtifactView from '@/components/artifacts/ArtifactView';
import { Button } from '@/components/ui/button';
import type { Kind, Shown } from '@/lib/artifacts';
import { useLightPrint } from '@/lib/print';
import { reveal } from '@/lib/reveal';
import { useTheme } from '@/lib/theme';

interface Props {
    title: string;
    kind: Kind;
    language: string | null;
    blocks: Shown['blocks'];
    source: Shown['source'];
    drawing: Shown['drawing'];
    savedAt: string;
}

/** What someone with the link sees. They have no account, so there's nothing here but the page. */
export default function Shared({ title, kind, language, blocks, source, drawing, savedAt }: Props) {
    const { url } = usePage();

    useTheme();
    useLightPrint();

    return (
        <main className="relative min-h-dvh">
            <Head title={reveal(title)} />
            <div data-scroller className="overflow-x-auto print:overflow-visible">
                <ArtifactView
                    alone
                    kind={kind}
                    title={title}
                    language={language}
                    shown={{ blocks, source, drawing, saved_at: savedAt }}
                    pictures={`${url.split(/[?#]/)[0]}/pictures/`}
                />
            </div>
            <footer className="mx-auto flex max-w-3xl items-center justify-between gap-4 px-5 pb-8 text-body-sm text-muted-foreground md:px-8 print:hidden">
                <p>Made with Nanocrew</p>
                <Button variant="ghost" size="sm" onClick={() => window.print()}>
                    <PrinterIcon /> Print or save as PDF
                </Button>
            </footer>
        </main>
    );
}
