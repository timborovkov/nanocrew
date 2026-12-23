import { Head, usePage } from '@inertiajs/react';
import { PrinterIcon } from 'lucide-react';

import PageArticle from '@/components/pages/PageArticle';
import { Button } from '@/components/ui/button';
import type { Block } from '@/lib/pages';
import { useLightPrint } from '@/lib/print';
import { reveal } from '@/lib/reveal';
import { useTheme } from '@/lib/theme';

interface Props {
    title: string;
    savedAt: string;
    blocks: Block[];
}

/** What someone with the link sees. They have no account, so there's nothing here but the page. */
export default function Shared({ title, savedAt, blocks }: Props) {
    const { url } = usePage();

    useTheme();
    useLightPrint();

    return (
        <main className="relative min-h-dvh">
            <Head title={reveal(title)} />
            <PageArticle
                title={title}
                savedAt={savedAt}
                blocks={blocks}
                pictures={`${url.split(/[?#]/)[0]}/pictures/`}
            />
            <footer className="mx-auto flex max-w-3xl items-center justify-between gap-4 px-5 pb-8 text-body-sm text-muted-foreground md:px-8 print:hidden">
                <p>Made with Nanocrew</p>
                <Button variant="ghost" size="sm" onClick={() => window.print()}>
                    <PrinterIcon /> Print or save as PDF
                </Button>
            </footer>
        </main>
    );
}
