import { Link, usePage } from '@inertiajs/react';
import { DownloadIcon, PaperclipIcon } from 'lucide-react';

import { buttonVariants } from '@/components/ui/button-variants';
import { BESIDE, besideAddress, fileAt } from '@/lib/beside';
import { fileSize } from '@/lib/files';
import type { SentFile } from '@/lib/types';
import { cn } from '@/lib/utils';

interface Props {
    files: SentFile[];
    /** Whether they're on the side of whoever is looking. */
    own?: boolean;
    /** Whether each can be downloaded right here, because that's what they're for. */
    downloads?: boolean;
}

/** The files that came with a message, with pictures below the rest. Each opens beside the chat. */
export default function Files({ files, own = false, downloads = false }: Props) {
    const isPicture = ({ image, href }: SentFile) => image && Boolean(href);
    const others = files.filter((file) => !isPicture(file));
    const pictures = files.filter(isPicture);

    return (
        <div className="flex max-w-full flex-col gap-2">
            {others.length > 0 && (
                <Row label="Files" files={others} own={own} downloads={downloads} />
            )}
            {pictures.length > 0 && (
                <Row label="Pictures" files={pictures} own={own} downloads={downloads} />
            )}
        </div>
    );
}

interface RowProps extends Required<Props> {
    label: string;
}

function Row({ label, files, own, downloads }: RowProps) {
    return (
        <ul
            aria-label={label}
            className={cn('flex max-w-full flex-wrap gap-2', own && 'justify-end')}
        >
            {files.map((file) => (
                <li key={file.id} className="flex max-w-full min-w-0 items-center gap-1">
                    <div className="min-w-0">
                        <File {...file} />
                    </div>
                    {downloads && file.href && (
                        <a
                            href={file.href}
                            download={file.name}
                            aria-label={`Download ${file.name}`}
                            className={buttonVariants({ variant: 'ghost', size: 'icon' })}
                        >
                            <DownloadIcon />
                        </a>
                    )}
                </li>
            ))}
        </ul>
    );
}

function File({ name, size, image, href }: SentFile) {
    const { url } = usePage();

    // Still on its way, so there's nothing to open yet...
    if (href === '') {
        return (
            <span className="flex items-center gap-2 rounded-3xl bg-chat-user px-4 py-2.5 text-body text-chat-user-foreground">
                <PaperclipIcon className="size-4 shrink-0" />
                <span className="truncate">{name}</span>
                <span className="shrink-0">{fileSize(size)}</span>
            </span>
        );
    }

    if (!href) {
        return (
            <span className="flex items-center gap-2 rounded-3xl bg-chat-nano px-4 py-2.5 text-body text-muted-foreground">
                <PaperclipIcon className="size-4 shrink-0" />
                <span className="truncate">{name}</span>
                <span className="shrink-0">No longer kept here</span>
            </span>
        );
    }

    const look = 'block rounded-3xl outline-none focus-visible:ring-3 focus-visible:ring-ring/50';
    const shown = image ? (
        <img
            src={href}
            alt={name}
            loading="lazy"
            className="h-40 max-w-full rounded-3xl bg-chat-nano object-cover"
        />
    ) : (
        <span className="flex items-center gap-2 rounded-3xl bg-chat-nano px-4 py-2.5 text-body hover:underline">
            <PaperclipIcon className="size-4 shrink-0 text-muted-foreground" />
            <span className="truncate">{name}</span>
            <span className="shrink-0 text-muted-foreground">{fileSize(size)}</span>
        </span>
    );
    const file = fileAt(href);

    // One that's just being sent is only in this browser...
    return file ? (
        <Link href={besideAddress(url, file)} {...BESIDE} className={look}>
            {shown}
        </Link>
    ) : (
        <a href={href} target="_blank" rel="noreferrer" className={look}>
            {shown}
        </a>
    );
}
