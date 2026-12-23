import type { ReactNode } from 'react';

/** What a chat shows before anything was said. */
export default function ChatStart({ face, children }: { face: ReactNode; children: ReactNode }) {
    return (
        <div className="flex min-h-0 flex-1 flex-col items-center justify-center gap-3 px-6 text-center">
            {face}
            <p className="max-w-xs text-body text-muted-foreground">{children}</p>
        </div>
    );
}
