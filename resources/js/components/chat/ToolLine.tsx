import type { LucideIcon } from 'lucide-react';
import { ChevronRightIcon } from 'lucide-react';
import type { ReactNode } from 'react';

import { cn } from '@/lib/utils';

interface Props {
    icon: LucideIcon;
    title: string;
    /** How it went, unless that's plain. */
    status?: ReactNode;
    /** Whether the title is code. */
    code?: boolean;
    /** Show everything, with no way to fold it, because someone has to decide on it. */
    pinned?: boolean;
    /** Whether it starts unfolded. */
    open?: boolean;
    /** What unfolds under the line. */
    children?: ReactNode;
}

/** More of a title than this may not fit on one line. */
const LONG = 48;

/** One quiet line for something a nano did, which unfolds if there's more to see. */
export default function ToolLine({
    icon: Icon,
    title,
    status,
    code = false,
    pinned = false,
    open = false,
    children,
}: Props) {
    const text = cn('min-w-0', code && 'font-mono text-label leading-4.5');
    const aside = <span className="shrink-0">{status}</span>;

    if (pinned) {
        return (
            <div data-from="tool" className="chat-tool text-foreground">
                <p className="flex gap-2">
                    <Icon aria-hidden="true" className="mt-0.5 size-3.5 shrink-0" />
                    <span className={cn(text, 'flex-1 break-words whitespace-pre-wrap')}>
                        {title}
                    </span>
                    <span className="text-muted-foreground">{aside}</span>
                </p>
                {children && <div className="chat-tool-body">{children}</div>}
            </div>
        );
    }

    if (!children && title.length <= LONG && !title.includes('\n')) {
        return (
            <p data-from="tool" className="chat-tool flex gap-2">
                <Icon aria-hidden="true" className="mt-0.5 size-3.5 shrink-0" />
                <span className={cn(text, 'break-words')}>{title}</span>
                {aside}
            </p>
        );
    }

    return (
        <details data-from="tool" open={open} className="chat-tool group/tool">
            <summary className="-mx-1.5 flex w-fit max-w-[calc(100%+0.75rem)] cursor-pointer list-none gap-2 rounded-md px-1.5 outline-none hover:text-foreground focus-visible:ring-3 focus-visible:ring-ring/50 pointer-coarse:py-2.75 [&::-webkit-details-marker]:hidden">
                <Icon aria-hidden="true" className="mt-0.5 size-3.5 shrink-0" />
                <span
                    className={cn(
                        text,
                        'truncate group-open/tool:break-words group-open/tool:whitespace-pre-wrap',
                    )}
                >
                    {title}
                </span>
                {aside}
                <ChevronRightIcon
                    aria-hidden="true"
                    className="mt-0.5 -ml-1 size-3.5 shrink-0 group-open/tool:rotate-90"
                />
            </summary>
            {children && <div className="chat-tool-body">{children}</div>}
        </details>
    );
}

/** Text under a tool line: what went in, or what came out. */
export function ToolText({ children }: { children: string }) {
    return (
        <pre className="max-h-72 overflow-auto rounded-lg bg-chat-nano px-3 py-2 font-mono text-label leading-4.5 break-words whitespace-pre-wrap">
            {children}
        </pre>
    );
}
