import { ReplyIcon, XIcon } from 'lucide-react';

import { writer } from '@/lib/replies';
import type { Answered } from '@/lib/replies';

interface Props {
    id: string;
    reply: Answered;
    /** What the nano is called. */
    nano: string;
    onCancel: () => void;
}

/** Which message the one being written answers, with a way out. */
export default function ReplyChip({ id, reply, nano, onCancel }: Props) {
    const own = reply.forwarded ? 'a forwarded message' : 'yourself';
    const who = reply.writer ?? (reply.by === 'user' ? own : writer(reply.by, nano));

    return (
        <div className="flex items-center gap-2 px-1.5 pt-1 pb-1.5 text-body-sm text-muted-foreground">
            <ReplyIcon aria-hidden="true" className="size-3.5 shrink-0" />
            <p id={id} dir="auto" className="min-w-0 flex-1 truncate">
                <span className="font-medium text-foreground">Replying to {who}</span>{' '}
                <span>{reply.text}</span>
            </p>
            <button
                type="button"
                aria-label="Cancel reply"
                className="relative grid size-6 shrink-0 place-items-center rounded-md outline-none after:absolute after:-inset-2 hover:text-foreground focus-visible:ring-2 focus-visible:ring-ring"
                onClick={onCancel}
            >
                <XIcon className="size-3.5" />
            </button>
        </div>
    );
}
