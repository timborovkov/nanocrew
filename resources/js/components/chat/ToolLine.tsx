import type { LucideIcon } from 'lucide-react';
import { ChevronRightIcon } from 'lucide-react';
import { createContext, use, useState } from 'react';
import type { ReactNode } from 'react';

import CodeText from '@/components/CodeText';
import { Spinner } from '@/components/ui/spinner';
import { cn } from '@/lib/utils';

interface Props {
    icon: LucideIcon;
    /** The address of a logo to show in place of the icon. */
    logo?: string;
    title: string;
    /** Something more to go by, under a pinned title. */
    detail?: string;
    /** How it went, unless that's plain. */
    status?: ReactNode;
    /** Whether the title is code. */
    code?: boolean;
    /** Show everything, with no way to fold it, because someone has to decide on it. */
    pinned?: boolean;
    /** Whether it starts unfolded. */
    open?: boolean;
    /** Whether it's going on right now. */
    running?: boolean;
    /** Called when someone unfolds it. */
    onOpen?: () => void;
    /** What unfolds under the line. */
    children?: ReactNode;
}

/** Whether the line is folded, so that code nobody looks at needs no colour. */
const Folded = createContext(false);

/** More of a title than this may not fit on one line. Code is wider. */
const LONG = 60;
const LONG_CODE = 48;

function fitsLine(title: string, code: boolean): boolean {
    return title.length <= (code ? LONG_CODE : LONG) && !title.includes('\n');
}

/** One quiet line for something a nano did, which unfolds if there's more to see. */
export default function ToolLine({
    icon,
    logo,
    title,
    detail,
    status,
    code = false,
    pinned = false,
    open = false,
    running = false,
    onOpen,
    children,
}: Props) {
    const [isOpen, setIsOpen] = useState(open);
    const text = cn('min-w-0', code && 'font-mono text-label leading-4.5', running && 'shimmer');
    const aside = <span className="shrink-0">{status}</span>;

    if (pinned) {
        return (
            <div data-from="tool" data-asks className="chat-tool text-foreground">
                <p className="flex gap-2">
                    <Sign icon={icon} logo={logo} />
                    <span className={cn(text, 'flex-1 break-words whitespace-pre-wrap')}>
                        {title}
                        {detail && (
                            <span className="block font-mono text-label break-all text-muted-foreground">
                                {detail}
                            </span>
                        )}
                    </span>
                    <span className="text-muted-foreground">{aside}</span>
                </p>
                {children && <div className="chat-tool-body">{children}</div>}
            </div>
        );
    }

    if (!children && fitsLine(title, code)) {
        return (
            <p data-from="tool" data-enter={running || undefined} className="chat-tool flex gap-2">
                <Sign icon={icon} logo={logo} />
                <span className={cn(text, 'break-words')}>{title}</span>
                {aside}
            </p>
        );
    }

    return (
        <details
            data-from="tool"
            data-enter={running || undefined}
            open={open}
            className="chat-tool group/tool"
            onToggle={(event) => {
                setIsOpen(event.currentTarget.open);

                if (event.currentTarget.open) {
                    onOpen?.();
                }
            }}
        >
            <summary className="-mx-1.5 flex w-fit max-w-[calc(100%+0.75rem)] cursor-pointer list-none gap-2 rounded-md px-1.5 outline-none hover:text-foreground focus-visible:ring-2 focus-visible:ring-ring pointer-coarse:py-2.75 [&::-webkit-details-marker]:hidden">
                <Sign icon={icon} logo={logo} />
                <span
                    className={cn(
                        text,
                        'truncate group-open/tool:break-words group-open/tool:whitespace-pre-wrap',
                        code && 'group-open/tool:text-foreground',
                    )}
                >
                    <CodeText language={code && isOpen ? 'bash' : undefined}>{title}</CodeText>
                </span>
                {aside}
                <ChevronRightIcon
                    aria-hidden="true"
                    className="mt-0.75 -ml-1 size-3.5 shrink-0 group-open/tool:rotate-90"
                />
            </summary>
            {children && (
                <Folded value={!isOpen}>
                    <div className="chat-tool-body">{children}</div>
                </Folded>
            )}
        </details>
    );
}

function Sign({ icon: Icon, logo }: Pick<Props, 'icon' | 'logo'>) {
    return logo ? (
        <img src={logo} alt="" className="mt-0.5 size-4 shrink-0 rounded-sm bg-logo-tile p-0.5" />
    ) : (
        <Icon aria-hidden="true" className="mt-0.5 size-4 shrink-0" />
    );
}

interface ToolStatusProps {
    text: string;
    busy?: boolean;
}

/** How it went, for a line's `status`. */
export function ToolStatus({ text, busy }: ToolStatusProps) {
    if (text === 'done') {
        return <span className="sr-only">done</span>;
    }

    if (text === 'waiting') {
        return text;
    }

    return (busy ?? text === 'running') ? (
        <span className="flex items-center gap-1.5">
            <Spinner className="size-3" /> {text}
        </span>
    ) : (
        <span className="text-warning">{text}</span>
    );
}

interface ToolTextProps {
    children: string;
    /** What it's written in, if it's code. */
    language?: string;
}

/** Text under a tool line: what went in, or what came out. */
export function ToolText({ children, language }: ToolTextProps) {
    const folded = use(Folded);

    return (
        <pre className="max-h-72 overflow-auto rounded-lg bg-chat-nano px-3 py-2 font-mono text-label leading-4.5 break-words whitespace-pre-wrap">
            <CodeText language={folded ? undefined : language}>{children}</CodeText>
        </pre>
    );
}
