import Face from '@/components/Face';
import { ShowSidebar } from '@/components/SidebarButton';
import { Skeleton } from '@/components/ui/skeleton';
import type { Look } from '@/lib/types';
import { cn } from '@/lib/utils';

interface Props {
    path: string;
    /** The nano whose page it is. What's known of it is already there. */
    nano?: Look & { id: number; name: string };
}

/** What a page that's still loading will look like, going by its address. */
export default function Loading({ path, nano }: Props) {
    const isChat = /^\/(nanos|groups)\/\d+$/.test(path);

    return (
        <div className="flex h-full animate-in flex-col bg-background duration-150 fade-in">
            <p role="status" className="sr-only">
                Loading
            </p>
            <div
                className={cn(
                    'app-bar flex shrink-0 items-center gap-3 px-4',
                    !isChat && 'border-b',
                )}
            >
                <ShowSidebar className="-ml-2" />
                {nano ? (
                    <>
                        <Face nano={nano} className="size-8" />
                        <span className="text-body font-medium">{nano.name}</span>
                    </>
                ) : (
                    <Skeleton className="h-4 w-28" />
                )}
            </div>
            {isChat ? <ChatShape /> : <LoadingRows className="p-5 md:p-8" />}
        </div>
    );
}

/** Lengths like those of a real talk. */
const MESSAGES = [
    { width: 'w-3/5', own: false },
    { width: 'w-2/5', own: true },
    { width: 'w-4/5', own: false, tall: true },
    { width: 'w-1/3', own: true },
    { width: 'w-1/2', own: false },
];

function ChatShape() {
    return (
        <>
            <div className="chat-column flex min-h-0 flex-1 flex-col justify-end gap-8 overflow-hidden pb-8">
                {MESSAGES.map(({ width, own, tall }) => (
                    <Skeleton
                        key={width}
                        className={cn(
                            'max-w-(--chat-measure) rounded-3xl',
                            tall ? 'h-28' : 'h-10',
                            own ? 'self-end bg-accent' : 'bg-chat-nano sm:ml-14',
                            width,
                        )}
                    />
                ))}
            </div>
            <div className="chat-column pb-4">
                <Skeleton className="h-24 rounded-4xl bg-chat-nano" />
            </div>
        </>
    );
}

const ROWS = ['w-2/5', 'w-3/5', 'w-1/2', 'w-1/3', 'w-2/3'];

/** A title and a few rows, for anything that isn't a chat. */
export function LoadingRows({ className }: { className?: string }) {
    return (
        <div className={cn('max-w-xl space-y-6', className)}>
            <Skeleton className="h-5 w-40" />
            <div className="space-y-3">
                {ROWS.map((width) => (
                    <div key={width} className="flex items-center gap-3 rounded-xl border p-4">
                        <Skeleton className="size-9 rounded-lg" />
                        <div className="flex-1 space-y-2">
                            <Skeleton className={cn('h-3.5', width)} />
                            <Skeleton className="h-3 w-4/5" />
                        </div>
                    </div>
                ))}
            </div>
        </div>
    );
}
