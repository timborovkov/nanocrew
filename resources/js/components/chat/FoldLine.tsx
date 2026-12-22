import { ChevronRightIcon, ListIcon } from 'lucide-react';

import { cn } from '@/lib/utils';

interface Props {
    text: string;
    open: boolean;
    onToggle: () => void;
}

/** Everything one run did, in a line. The calls show in their own places once it's open. */
export default function FoldLine({ text, open, onToggle }: Props) {
    return (
        <div data-from="tool" className="chat-tool">
            <button
                type="button"
                aria-expanded={open}
                onClick={onToggle}
                className="-mx-1.5 flex max-w-[calc(100%+0.75rem)] gap-2 rounded-md px-1.5 text-start outline-none hover:text-foreground focus-visible:ring-3 focus-visible:ring-ring/50 pointer-coarse:py-2.75"
            >
                <ListIcon aria-hidden="true" className="mt-0.5 size-3.5 shrink-0" />
                <span className="tabular-nums">{text}</span>
                <ChevronRightIcon
                    aria-hidden="true"
                    className={cn('mt-0.5 -ml-1 size-3.5 shrink-0', open && 'rotate-90')}
                />
            </button>
        </div>
    );
}
