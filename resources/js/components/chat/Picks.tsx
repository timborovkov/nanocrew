// Adapted from Rakazo (https://github.com/elie222/rakazo), Apache-2.0. Changed for Nanocrew.
import { PaperclipIcon, XIcon } from 'lucide-react';

import { fileSize } from '@/lib/files';
import type { Picked } from '@/lib/files';

interface Props {
    picks: Picked[];
    onRemove: (pick: Picked) => void;
}

/** The files that go along with the message being written. */
export default function Picks({ picks, onRemove }: Props) {
    return (
        <ul aria-label="Files to send" className="mb-3 flex flex-wrap items-center gap-2">
            {picks.map((pick) => (
                <li
                    key={pick.id}
                    className="relative flex h-14 max-w-60 items-center gap-2 rounded-xl border bg-card text-body-sm"
                >
                    {pick.preview ? (
                        <img
                            src={pick.preview}
                            alt={pick.file.name}
                            className="size-14 rounded-xl object-cover"
                        />
                    ) : (
                        <>
                            <PaperclipIcon className="ml-3 size-4 shrink-0 text-muted-foreground" />
                            <span className="min-w-0 pr-4">
                                <span className="block truncate">{pick.file.name}</span>
                                <span className="text-muted-foreground">
                                    {fileSize(pick.file.size)}
                                </span>
                            </span>
                        </>
                    )}
                    <button
                        type="button"
                        aria-label={`Remove ${pick.file.name}`}
                        onClick={() => onRemove(pick)}
                        className="absolute -top-2 -right-2 grid size-6 place-items-center after:absolute after:-inset-2 rounded-full border bg-card text-muted-foreground shadow-xs outline-none hover:text-foreground focus-visible:ring-3 focus-visible:ring-ring/50"
                    >
                        <XIcon className="size-3.5" />
                    </button>
                </li>
            ))}
        </ul>
    );
}
