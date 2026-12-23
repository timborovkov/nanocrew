import { CheckIcon, CopyIcon } from 'lucide-react';
import { useState } from 'react';

import { Button } from '@/components/ui/button';
import { copyText } from '@/lib/clipboard';
import { cn } from '@/lib/utils';

interface Props {
    label: string;
    /** Read when it's pressed, so it copies what's there at that moment. */
    read: () => string;
    className?: string;
}

export default function CopyButton({ label, read, className }: Props) {
    const [result, setResult] = useState<'copied' | 'failed' | null>(null);

    async function copy() {
        setResult((await copyText(read())) ? 'copied' : 'failed');
        setTimeout(() => setResult(null), 1500);
    }

    return (
        <span
            data-result={result}
            className={cn(
                'transition-opacity focus-within:opacity-100',
                className,
                result && 'opacity-100',
            )}
        >
            <Button
                variant="ghost"
                size="icon-sm"
                aria-label={label}
                className="text-muted-foreground"
                onClick={() => void copy()}
            >
                {result === 'copied' ? <CheckIcon /> : <CopyIcon />}
            </Button>
            <span role="status" className="sr-only">
                {result === 'copied' && 'Copied'}
                {result === 'failed' && 'Couldn’t copy'}
            </span>
        </span>
    );
}
