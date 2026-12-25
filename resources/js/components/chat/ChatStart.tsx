import type { ReactNode } from 'react';

interface Props {
    face: ReactNode;
    /** Something to begin with, under the text. */
    ideas?: ReactNode;
    children: ReactNode;
}

/** What a chat shows before anything was said. */
export default function ChatStart({ face, ideas, children }: Props) {
    return (
        <div className="flex min-h-0 flex-1 flex-col overflow-y-auto px-6">
            <div className="m-auto flex w-full max-w-md flex-col items-center gap-3 py-4 text-center">
                {face}
                <p className="max-w-xs text-body text-muted-foreground">{children}</p>
                {ideas}
            </div>
        </div>
    );
}
