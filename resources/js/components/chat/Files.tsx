import { PaperclipIcon } from 'lucide-react';

import { fileSize } from '@/lib/files';
import type { SentFile } from '@/lib/types';

/** The files sent with a message. An image opens in a new tab, and anything else downloads. */
export default function Files({ nanoId, files }: { nanoId: number; files: SentFile[] }) {
    return (
        <ul aria-label="Files" className="flex max-w-full flex-wrap items-end justify-end gap-1">
            {files.map(({ id, name, size, image }) => (
                <li key={id} className="max-w-full">
                    <a
                        href={`/nanos/${nanoId}/uploads/${id}`}
                        target={image ? '_blank' : undefined}
                        rel="noreferrer"
                        className="block rounded-2xl outline-none focus-visible:ring-3 focus-visible:ring-ring/50"
                    >
                        {image ? (
                            <img
                                src={`/nanos/${nanoId}/uploads/${id}`}
                                alt={name}
                                loading="lazy"
                                className="h-40 max-w-full rounded-2xl bg-chat-nano object-cover"
                            />
                        ) : (
                            <span className="flex items-center gap-2 rounded-2xl bg-chat-nano px-3 py-2 text-body hover:underline">
                                <PaperclipIcon className="size-4 shrink-0 text-muted-foreground" />
                                <span className="truncate">{name}</span>
                                <span className="shrink-0 text-muted-foreground">
                                    {fileSize(size)}
                                </span>
                            </span>
                        )}
                    </a>
                </li>
            ))}
        </ul>
    );
}
