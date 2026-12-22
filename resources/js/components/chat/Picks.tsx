import { PaperclipIcon, XIcon } from 'lucide-react';

import { fileSize } from '@/lib/files';
import type { Picked } from '@/lib/files';

interface Props {
    picks: Picked[];
    onRemove: (pick: Picked) => void;
}

/** The files that go with the message being written, each with a way to leave it out. */
export default function Picks({ picks, onRemove }: Props) {
    return (
        <ul aria-label="Files to send" className="flex flex-wrap gap-2 p-1.5 pb-2">
            {picks.map((pick) => (
                <li
                    key={pick.id}
                    className="flex h-10 max-w-64 items-center gap-2 rounded-lg bg-muted pr-1 text-body-sm"
                >
                    <Preview pick={pick} />
                    <button
                        type="button"
                        aria-label={`Remove ${pick.file.name}`}
                        className="relative grid size-6 shrink-0 place-items-center rounded-md text-muted-foreground outline-none after:absolute after:-inset-2 hover:text-foreground focus-visible:ring-3 focus-visible:ring-ring/50"
                        onClick={() => onRemove(pick)}
                    >
                        <XIcon className="size-3.5" />
                    </button>
                </li>
            ))}
        </ul>
    );
}

function Preview({ pick: { file, preview } }: { pick: Picked }) {
    return (
        <>
            {preview ? (
                <img src={preview} alt="" className="size-10 rounded-lg object-cover" />
            ) : (
                <PaperclipIcon className="ml-2.5 size-3.5 shrink-0 text-muted-foreground" />
            )}
            <span className="truncate">{file.name}</span>
            <span className="shrink-0 text-muted-foreground">{fileSize(file.size)}</span>
        </>
    );
}
