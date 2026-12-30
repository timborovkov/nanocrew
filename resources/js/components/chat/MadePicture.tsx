import { useState } from 'react';

import type { MadePicture as Made } from '@/lib/tools';
import { workspacePath } from '@/lib/tools';
import { fileUrl } from '@/lib/workspace';

/** A picture that a nano made, from its files. */
export default function MadePicture({ nanoId, path, width, height }: Made & { nanoId: number }) {
    const [gone, setGone] = useState(false);

    if (gone) {
        return (
            <p className="px-3 py-2 text-muted-foreground">
                This picture can’t be shown. The nano’s computer is off, or the file is gone.
            </p>
        );
    }

    return (
        <a href={fileUrl(nanoId, path)} download title="Download it">
            <img
                src={fileUrl(nanoId, path, '/image')}
                alt={`Made by the nano: ${workspacePath(path)}`}
                width={width}
                height={height}
                className="h-auto max-h-96 w-auto max-w-full rounded-lg border bg-chat-nano"
                onError={() => setGone(true)}
            />
        </a>
    );
}
