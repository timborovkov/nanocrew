import { Link, usePage } from '@inertiajs/react';
import { ChevronRightIcon } from 'lucide-react';
import type { LucideIcon } from 'lucide-react';
import type { ReactNode } from 'react';

import { Spinner } from '@/components/ui/spinner';
import { BESIDE, besideAddress } from '@/lib/beside';
import type { Beside } from '@/lib/beside';
import { cn } from '@/lib/utils';

interface Props {
    /** What it opens beside the chat. */
    opens: Beside;
    icon: LucideIcon;
    name: string;
    working: boolean;
    /** What it's made for, or who does it. On a phone it shows too, so keep it short. */
    kind?: string;
    /** More about that, where there's room. */
    detail?: string;
    /** What it does now, or how it went. */
    children: ReactNode;
    /** For how long it has worked. */
    worked?: string;
    /** What came of it, after the line. */
    result?: ReactNode;
    /** Left out if there's nothing to stop. */
    stop?: ReactNode;
}

/** One line in a chat for work that goes on beside it. */
export default function BesideLine(props: Props) {
    const {
        opens,
        icon: Icon,
        name,
        working,
        kind,
        detail,
        children,
        worked,
        result,
        stop,
    } = props;
    const { url } = usePage();

    return (
        <div
            data-from="tool"
            className="chat-tool @container/beside flex min-h-6 items-center gap-1"
        >
            <Link
                href={besideAddress(url, opens)}
                {...BESIDE}
                className="-ml-1.5 flex min-w-0 flex-1 items-center gap-2 rounded-md px-1.5 outline-none hover:text-foreground focus-visible:ring-2 focus-visible:ring-ring pointer-coarse:py-2.75"
            >
                {working ? (
                    <Spinner aria-hidden="true" className="size-3.5 shrink-0" />
                ) : (
                    <Icon aria-hidden="true" className="size-3.5 shrink-0" />
                )}
                <span
                    className={cn(
                        'shrink-0 truncate text-foreground',
                        kind ? 'max-w-2/5 @lg/beside:max-w-1/2' : 'max-w-1/2',
                    )}
                >
                    {name}
                </span>
                {kind && <span className="shrink-0">{kind}</span>}
                {/* On a phone there's no room for it, and the panel says it too. */}
                {detail && (
                    <span className="-ml-1 hidden max-w-1/3 shrink-0 truncate @lg/beside:inline">
                        · {detail}
                    </span>
                )}
                {children}
                <ChevronRightIcon aria-hidden="true" className="-ml-1 size-3.5 shrink-0" />
                {worked && <span className="ml-auto shrink-0 tabular-nums">{worked}</span>}
            </Link>
            {result}
            {/* The times stay in line, whether there's something to stop or not. */}
            <span className="flex w-6 shrink-0 justify-center pointer-coarse:w-10">{stop}</span>
        </div>
    );
}

interface DoingProps {
    children: string;
    /** Whether it's a command. */
    code?: boolean;
    /** Whether it didn't get to its end. */
    bad?: boolean;
}

/** What it does now, or how it went. */
export function Doing({ children, code = false, bad = false }: DoingProps) {
    return (
        <span
            className={cn(
                'min-w-0 truncate',
                code && 'font-mono text-label leading-4.5',
                bad && 'text-warning',
            )}
        >
            {children}
        </span>
    );
}
