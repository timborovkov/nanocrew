import { CodeXmlIcon, DownloadIcon, EllipsisIcon, XIcon } from 'lucide-react';
import { useState } from 'react';

import DrawingImage from '@/components/artifacts/DrawingImage';
import HtmlFrame from '@/components/artifacts/HtmlFrame';
import MissingLibraries from '@/components/artifacts/MissingLibraries';
import SourceText from '@/components/artifacts/SourceText';
import CopyItem from '@/components/chat/CopyItem';
import PageText from '@/components/pages/PageText';
import PdfPages from '@/components/chat/PdfPages';
import SidePanel from '@/components/SidePanel';
import { Button } from '@/components/ui/button';
import { buttonVariants } from '@/components/ui/button-variants';
import {
    DropdownMenu,
    DropdownMenuContent,
    DropdownMenuItem,
    DropdownMenuTrigger,
} from '@/components/ui/dropdown-menu';
import { fileSize, hasLongLines } from '@/lib/files';
import { languageOf } from '@/lib/highlight';
import type { OpenedFile } from '@/lib/types';

interface Props {
    file: OpenedFile;
    /** Where it's downloaded from. */
    href: string;
    onClose: () => void;
}

/** A file from a chat, beside it. */
export default function FilePanel({ file, href, onClose }: Props) {
    const { name, size, kind, text } = file;
    const [asCode, setAsCode] = useState(false);
    const hasPages = file.pages.length > 0;
    const hasPreview = kind === 'document' || kind === 'html' || kind === 'drawing' || hasPages;

    return (
        <SidePanel
            wide
            label={name}
            onClose={onClose}
            bar={
                <>
                    <div className="min-w-0 flex-1">
                        <h2 className="truncate text-body font-medium">{name}</h2>
                        <p className="text-label text-muted-foreground">{fileSize(size)}</p>
                    </div>
                    {asCode && (
                        <Button variant="secondary" size="sm" onClick={() => setAsCode(false)}>
                            Preview
                        </Button>
                    )}
                    <a
                        href={href}
                        download={name}
                        aria-label="Download"
                        className={buttonVariants({ variant: 'ghost', size: 'icon' })}
                    >
                        <DownloadIcon />
                    </a>
                    {text && (
                        <DropdownMenu>
                            <DropdownMenuTrigger
                                render={<Button variant="ghost" size="icon" aria-label="More" />}
                            >
                                <EllipsisIcon />
                            </DropdownMenuTrigger>
                            <DropdownMenuContent align="end" className="w-40">
                                <CopyItem read={() => text} />
                                {hasPreview && !asCode && (
                                    <DropdownMenuItem onClick={() => setAsCode(true)}>
                                        <CodeXmlIcon />
                                        {kind === 'document' || hasPages
                                            ? 'Show the text'
                                            : 'Show the code'}
                                    </DropdownMenuItem>
                                )}
                            </DropdownMenuContent>
                        </DropdownMenu>
                    )}
                    <Button variant="ghost" size="icon" aria-label="Close" onClick={onClose}>
                        <XIcon />
                    </Button>
                </>
            }
        >
            <div className="flex h-full flex-col">
                <Missing file={file} />
                {file.misses_libraries && !asCode && <MissingLibraries />}
                <div
                    // What it's made of starts at the top...
                    key={String(asCode)}
                    data-scroller
                    className="min-h-0 flex-1 overflow-auto"
                >
                    <Content file={file} href={href} asCode={asCode} />
                </div>
            </div>
        </SidePanel>
    );
}

/** Says what of the file isn't here. */
function Missing({ file: { kind, pages, is_cut: isCut } }: Pick<Props, 'file'>) {
    const isOnlyText = kind === 'pdf' && pages.length === 0;

    if (!isOnlyText && !isCut) {
        return null;
    }

    return (
        <p className="shrink-0 border-b bg-card px-5 py-2 text-body-sm text-muted-foreground">
            {isOnlyText
                ? `This is ${isCut ? 'the start of the text' : 'only the text'} in the PDF. Download it to see its pages.`
                : 'This is only the start. Download the file to see the rest.'}
        </p>
    );
}

interface ContentProps extends Pick<Props, 'file' | 'href'> {
    asCode: boolean;
}

/** A stranger may have written what's in it, so it's drawn by the same parts as an artifact. */
function Content({ file, href, asCode }: ContentProps) {
    const { name, kind, text, pages } = file;

    if (kind === 'image') {
        return (
            <div className="grid min-h-full place-items-center p-5">
                <img src={href} alt={name} className="max-w-full rounded-xl" />
            </div>
        );
    }

    if (kind === 'other') {
        return <Nothing>This kind of file can’t be shown here. Download it to open it.</Nothing>;
    }

    if (pages.length > 0 && !asCode) {
        return <PdfPages pages={pages} href={href} />;
    }

    if (!text.trim()) {
        return <Nothing>This file is empty.</Nothing>;
    }

    if (kind === 'text' || (asCode && kind !== 'pdf')) {
        return <SourceText source={text} language={languageOf(name)} wraps={!hasLongLines(name)} />;
    }

    if (kind === 'html') {
        return <HtmlFrame id={href} source={text} title={name} />;
    }

    if (kind === 'drawing') {
        return (
            <div className="flex min-h-full flex-col p-5">
                <DrawingImage canShow source={text} title={name} />
            </div>
        );
    }

    return (
        <article className="mx-auto w-full max-w-3xl px-5 py-8 md:px-8">
            <PageText text={text} title="h2" />
        </article>
    );
}

function Nothing({ children }: { children: string }) {
    return <p className="px-5 py-10 text-center text-body text-muted-foreground">{children}</p>;
}
